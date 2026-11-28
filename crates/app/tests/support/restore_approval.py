"""Synthetic operator record; private material never leaves the temporary directory."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import uuid
import hashlib


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    os.umask(0o077)

    def openssl(*args):
        subprocess.run(['openssl', *args], cwd=root, check=True, timeout=5,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    openssl('genpkey', '-algorithm', 'ED25519', '-out', 'issuer')
    openssl('pkey', '-in', 'issuer', '-pubout', '-out', 'issuer.pub')
    now = int(time.time())
    # The protected operator configuration is the source of the expected values.
    target, generation, instance = (str(uuid.uuid4()) for _ in range(3))
    binding = hashlib.sha256(os.urandom(32)).hexdigest()
    approval = dict(version=1, operator='fixture-owner', scope='fresh-factor-enrollment',
                    approval_id=str(uuid.uuid4()), generation=generation,
                    database_instance=instance, target=target,
                    identity_binding=binding, issued_at=now,
                    expires_at=now + 300)
    (root / 'manifest').write_bytes(json.dumps(approval, sort_keys=True).encode('ascii'))
    (root / 'gate').write_bytes(b'closed\n')
    openssl('pkeyutl', '-sign', '-rawin', '-inkey', 'issuer', '-in', 'manifest', '-out', 'sig')
    openssl('pkeyutl', '-verify', '-rawin', '-pubin', '-inkey', 'issuer.pub',
            '-in', 'manifest', '-sigfile', 'sig')
    target_b = str(uuid.uuid4())
    env = dict(PATH=os.environ['PATH'], TANKHOR_RESTORE_GATE=str(root / 'gate'),
               TANKHOR_RESTORE_APPROVAL_KEY=str(root / 'issuer.pub'),
               TANKHOR_RESTORE_OPERATOR='fixture-owner',
               TANKHOR_RESTORE_GENERATION=generation,
               TANKHOR_RESTORE_DATABASE_INSTANCE=instance,
               TANKHOR_RESTORE_EXPECTED_TARGET=target,
               TANKHOR_RESTORE_EXPECTED_IDENTITY_BINDING=binding)
    result = subprocess.run([sys.argv[1], 'restore-authorize-enrollment',
                             '--manifest', str(root / 'manifest'), '--signature', str(root / 'sig'),
                             '--target-id', target_b], env=env, capture_output=True, timeout=5)
    assert result.returncode != 0
    assert b'unsupported command' not in result.stderr, 'restore approval command is missing'
    assert b'restore approval refused' in result.stderr, 'expected a redacted approval refusal'
    assert not result.stdout and target_b.encode() not in result.stderr
    assert (root / 'gate').read_bytes() == b'closed\n'

    def validate():
        return subprocess.run([sys.argv[1], 'restore-authorize-enrollment',
                               '--manifest', str(root/'manifest'), '--signature', str(root/'sig'),
                               '--target-id', target], env=env, capture_output=True, timeout=5)

    ok = validate()
    assert ok.returncode == 0 and ok.stdout == b'operator approval validated\n' and not ok.stderr
    for changes in ({'generation': str(uuid.uuid4())}, {'operator':'fixture-other'},
                    {'database_instance':str(uuid.uuid4())}, {'identity_binding':'ba'*32},
                    {'scope':'console-access'}, {'expires_at':now-1}, {'issued_at':now+120}):
        (root/'manifest').write_text(json.dumps(dict(approval, **changes)))
        openssl('pkeyutl','-sign','-rawin','-inkey','issuer','-in','manifest','-out','sig')
        rejection = validate()
        assert rejection.returncode != 0 and rejection.stderr == b'restore approval refused\n'
    (root/'manifest').write_text(json.dumps(approval))
    (root/'sig').write_bytes(bytes(64))
    rejected = validate()
    assert rejected.returncode != 0 and not rejected.stdout and rejected.stderr == b'restore approval refused\n'
    assert (root/'gate').read_bytes() == b'closed\n'
