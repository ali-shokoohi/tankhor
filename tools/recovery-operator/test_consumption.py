import base64
import hashlib
import json
import subprocess
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

import rfc8785

import consumption as verifier


class MissingEvidenceTest(unittest.TestCase):
    def test_absent_evidence_precedes_trust_tool_and_io(self):
        with patch('subprocess.run', side_effect=AssertionError), \
             patch('tempfile.TemporaryDirectory', side_effect=AssertionError), \
             self.assertRaises(verifier.MissingEvidence):
            verifier.verify(None, None, trust=None, now=123)


class StatementTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.root = Path(tmp.name)
        for name in ('coordinator', 'operator'):
            cls.command('genpkey', '-algorithm', 'ED25519', '-out', name)
        key = cls.command('pkey', '-in', 'coordinator', '-pubout')
        # Independent operator configuration and controlled transaction inputs.
        raw = b'{"identity":"synthetic"}\n'
        cls.trust = verifier.Trust(key, 'fixture-coordinator', 'fixture-key',
                                  'fixture-security-journal', raw, {
            'approval_id': 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa',
            'target_id': 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb',
            'restore_generation': 'cccccccc-cccc-4ccc-8ccc-cccccccccccc',
            'database_instance': 'dddddddd-dddd-4ddd-8ddd-dddddddddddd',
            'registry_consumption_id': 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee',
            'identity_binding': 'ab' * 32, 'scope': 'fresh-factor-enrollment',
            'journal_reservation_id': 'AQ', 'journal_version': 'Ag'})

    @classmethod
    def command(cls, *args):
        return subprocess.run(['/usr/bin/openssl', *args], cwd=cls.root,
                              check=True, capture_output=True, timeout=5).stdout

    def setUp(self):
        self.statement = dict(self.trust.expected, issuer='fixture-coordinator', key_id='fixture-key',
            approval_sha256=hashlib.sha256(b'{"identity":"synthetic"}\n').hexdigest(),
            statement_type='TankhorRestoreConsumption/v1',
            claim='worm-reservation-confirmed-then-registry-consumption-committed',
            issued_at=100, expires_at=200)

    def sign(self, payload, key='coordinator'):
        (self.root / 'input').write_bytes(payload)
        return self.command('pkeyutl', '-sign', '-rawin', '-inkey', key, '-in', 'input')

    def check(self, payload, signature, now=150):
        verifier.verify(payload, signature, trust=self.trust, now=now)

    def test_coordinator_signature_and_half_open_interval(self):
        p = rfc8785.dumps(self.statement)
        s = self.sign(p)
        self.check(p, s, 100)
        self.check(p, s, 199)
        for now in (99, 200):
            with self.subTest(now=now), self.assertRaises(verifier.InvalidEvidence):
                self.check(p, s, now)

    def test_operator_key_and_tampered_bytes_fail_signature(self):
        p = rfc8785.dumps(self.statement)
        with self.assertRaises(verifier.InvalidSignature):
            self.check(p, self.sign(p, 'operator'))
        with self.assertRaises(verifier.InvalidSignature):
            self.check(rfc8785.dumps(dict(self.statement, expires_at=201)), self.sign(p))

    def test_resigned_mismatches(self):
        fields = {k: 'ffffffff-ffff-4fff-8fff-ffffffffffff' for k in
                  ('approval_id','target_id','restore_generation','database_instance','registry_consumption_id')}
        fields.update(issuer='other', key_id='other-key', scope='management',
                      journal_reservation_id='Aw', journal_version='BA', identity_binding='cd'*32,
                      approval_sha256='ef'*32, claim='unordered', statement_type='v2')
        for field, value in fields.items():
            p = rfc8785.dumps(dict(self.statement, **{field: value}))
            with self.subTest(field=field), self.assertRaises(verifier.InvalidEvidence):
                self.check(p, self.sign(p))

    def test_signed_ambiguous_or_noncanonical_input(self):
        p = rfc8785.dumps(self.statement)
        for raw in (p+b'\n', b'\xef\xbb\xbf'+p, p+b'{}', p.replace(b'{', b'{"\\u0063laim":"other",', 1),
                    json.dumps(self.statement).encode(), b'\xff'):
            with self.subTest(case=len(raw)), self.assertRaises(verifier.InvalidEvidence):
                self.check(raw, self.sign(raw))

    def test_exact_schema_and_encodings(self):
        bad = [dict(self.statement, **{k:v}) for k,v in (
            ('extra','x'),('issued_at',True),('expires_at',2**53),('issued_at',-1),
            ('expires_at',100),('key_id','../key'),('target_id','0'*8+'-0000-0000-0000-'+'0'*12),
            ('approval_id',self.statement['approval_id'].upper()),('identity_binding','AB'*32),
            ('journal_version','Ag=='),('journal_version','Ah'),('journal_reservation_id',''))]
        missing = self.statement.copy(); del missing['claim']; bad.append(missing)
        for obj in bad:
            p = json.dumps(obj, sort_keys=True, separators=(',', ':')).encode()
            with self.subTest(case=bad.index(obj)), self.assertRaises(verifier.InvalidEvidence):
                self.check(p, self.sign(p))

    def test_missing_trust_and_verifier_tool_failure(self):
        p = rfc8785.dumps(self.statement); s = self.sign(p)
        for trust in (None, replace(self.trust, namespace=''), replace(self.trust, coordinator_pem=b'')):
            with self.assertRaises(verifier.VerificationUnavailable):
                verifier.verify(p, s, trust=trust, now=150)
        with patch('subprocess.run', side_effect=FileNotFoundError), self.assertRaises(verifier.VerificationUnavailable):
            self.check(p, s)

    def test_signature_must_be_raw_64_bytes(self):
        p = rfc8785.dumps(self.statement); s = self.sign(p)
        for encoded in (s[:-1], base64.b64encode(s)):
            with self.assertRaises(verifier.InvalidEvidence):
                self.check(p, encoded)
