"""Local §7 statement verification only. No registry, journal or grant client."""
import base64
import binascii
import hashlib
import json
import re
import subprocess
import tempfile
from dataclasses import dataclass
from pathlib import Path
from uuid import UUID

import rfc8785


class InvalidEvidence(ValueError):
    pass


class MissingEvidence(InvalidEvidence):
    pass


class InvalidSignature(InvalidEvidence):
    pass


class VerificationUnavailable(RuntimeError):
    pass


@dataclass(frozen=True, repr=False)
class Trust:
    """Owner-controlled inputs. Reservation/version IDs are scoped to namespace."""
    coordinator_pem: bytes
    issuer: str
    key_id: str
    namespace: str
    original_approval: bytes
    expected: dict[str, str]


IDS = ('approval_id', 'target_id', 'restore_generation', 'database_instance',
       'registry_consumption_id')
JOURNAL = ('journal_reservation_id', 'journal_version')
BINDINGS = {*IDS, *JOURNAL, 'identity_binding', 'scope'}
TIMES = {'issued_at', 'expires_at'}
FIELDS = BINDINGS | TIMES | {'approval_sha256', 'issuer', 'key_id', 'claim', 'statement_type'}
LABEL = re.compile(r'[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}')


def _unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise InvalidEvidence('duplicate member')
        result[key] = value
    return result


def _parse(payload):
    try:
        obj = json.loads(payload.decode('utf-8'), object_pairs_hook=_unique)
        if type(obj) is not dict or obj.keys() != FIELDS:
            raise ValueError
        if not all(type(obj[k]) is str for k in FIELDS - TIMES):
            raise ValueError
        if not all(type(obj[k]) is int and 0 <= obj[k] < 2**53 for k in TIMES):
            raise ValueError
        for k in IDS:
            value = UUID(obj[k])
            if not value.int or str(value) != obj[k]:
                raise ValueError
        for k in ('identity_binding', 'approval_sha256'):
            if not re.fullmatch('[0-9a-f]{64}', obj[k]):
                raise ValueError
        for k in JOURNAL:
            text = obj[k]
            if not re.fullmatch('[A-Za-z0-9_-]+', text):
                raise ValueError
            decoded = base64.b64decode(text + '=' * (-len(text) % 4), altchars=b'-_', validate=True)
            if base64.urlsafe_b64encode(decoded).rstrip(b'=').decode('ascii') != text:
                raise ValueError
        if not all(LABEL.fullmatch(obj[k]) for k in ('issuer', 'key_id')):
            raise ValueError
        if rfc8785.dumps(obj) != payload:
            raise ValueError
    except (ValueError, RecursionError, OverflowError):
        raise InvalidEvidence('invalid statement encoding') from None
    return obj


def _check_pin(pem):
    # RFC 8410: Ed25519 SPKI has absent parameters and exactly 32 key octets.
    match = re.fullmatch(rb'-----BEGIN PUBLIC KEY-----\r?\n([A-Za-z0-9+/=\r\n]+)\r?\n-----END PUBLIC KEY-----\r?\n?', pem)
    try:
        der = base64.b64decode(b''.join(match[1].splitlines()), validate=True) if match else b''
    except binascii.Error:
        der = b''
    if len(der) != 44 or not der.startswith(bytes.fromhex('302a300506032b6570032100')):
        raise VerificationUnavailable('invalid coordinator key configuration')


def _verify_signature(pem, payload, signature):
    try:
        with tempfile.TemporaryDirectory(prefix='tankhor-consumption-') as directory:
            root = Path(directory)
            for name, data in [('pin', pem), ('payload', payload), ('signature', signature)]:
                (root / name).write_bytes(data)
            result = subprocess.run(['/usr/bin/openssl', 'pkeyutl', '-verify', '-rawin',
                '-pubin', '-inkey', 'pin', '-in', 'payload', '-sigfile', 'signature'],
                cwd=root, env={'LC_ALL': 'C'}, capture_output=True, timeout=5, check=False)
    except (OSError, subprocess.SubprocessError):
        raise VerificationUnavailable('coordinator verifier unavailable') from None
    if result.returncode == 1 and result.stdout.strip() == b'Signature Verification Failure':
        raise InvalidSignature('invalid coordinator signature')
    if result.returncode != 0:
        raise VerificationUnavailable('coordinator verifier failed')


def verify(payload: bytes | None, signature: bytes | None, *, trust: Trust | None, now: int) -> None:
    """Raise on refusal. A normal return attests only to local verification."""
    if payload is None or signature is None:
        raise MissingEvidence('missing coordinator evidence')
    if type(payload) is not bytes or type(signature) is not bytes or len(signature) != 64:
        raise InvalidEvidence('invalid wire representation')
    if (not isinstance(trust, Trust) or type(trust.coordinator_pem) is not bytes
            or type(trust.namespace) is not str or not trust.namespace.strip()
            or type(trust.original_approval) is not bytes or not trust.original_approval
            or type(trust.expected) is not dict or trust.expected.keys() != BINDINGS
            or not all(type(v) is str for v in trust.expected.values())
            or type(now) is not int):
        raise VerificationUnavailable('missing trusted context')
    _check_pin(trust.coordinator_pem)
    obj = _parse(payload)
    _verify_signature(trust.coordinator_pem, payload, signature)
    if (obj['statement_type'] != 'TankhorRestoreConsumption/v1'
            or obj['claim'] != 'worm-reservation-confirmed-then-registry-consumption-committed'
            or obj['scope'] != 'fresh-factor-enrollment'
            or obj['issuer'] != trust.issuer or obj['key_id'] != trust.key_id
            or not obj['issued_at'] <= now < obj['expires_at']
            or obj['approval_sha256'] != hashlib.sha256(trust.original_approval).hexdigest()
            or any(obj[k] != v for k, v in trust.expected.items())):
        raise InvalidEvidence('statement does not match trusted context')
