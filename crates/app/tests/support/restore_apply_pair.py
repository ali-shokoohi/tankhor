"""Executable contract, synthetic keys, inherited socket pairs only; never a TCP listener."""
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import socket
import ssl
import struct
import subprocess as sp
import sys
import tempfile
import threading
import time
from urllib.parse import unquote, urlsplit
import uuid

import rfc8785


def exercise(root, maintenance_factor=None):
    def openssl(*args):
        return sp.run(['openssl', *args], cwd=root, check=True, capture_output=True, timeout=10).stdout

    # Rust just provisioned this DB, named for the test process which launched us.
    # Reject other databases before connecting. Only the harness gets migration credentials.
    db_name = f'restore_apply_{os.getppid()}'
    if maintenance_factor is not None:
        assert maintenance_factor in ('passkey', 'totp')
        db_name = f'maintenance_{maintenance_factor}_{os.getppid()}'
    runtime = urlsplit(os.environ['DATABASE_URL'])
    migration = urlsplit(os.environ['FIXTURE_MIGRATION_URL'])
    for u, role in [(runtime, 'runtime'), (migration, 'migration')]:
        assert u.hostname in ('127.0.0.1', 'localhost', '::1') and u.port == runtime.port
        assert u.hostname == runtime.hostname and u.path == '/' + db_name
        assert u.username == 'tankhor_fixture_' + role and not u.query and not u.fragment

    def sql(query, u=runtime):
        # Each invocation establishes a fresh connection; no URL in argv.
        env = dict(PATH=os.environ['PATH'], PGUSER=u.username, PGPASSWORD=unquote(u.password),
                   PGHOST=u.hostname, PGPORT=str(u.port), PGDATABASE=u.path[1:])
        return sp.run(['psql', '-XAtq', '-v', 'ON_ERROR_STOP=1'], env=env, input=query,
                      text=True, check=True, capture_output=True, timeout=10).stdout.strip()

    for u in (runtime, migration):
        assert sql('SELECT current_user, current_database()', u) == f'{u.username}|{db_name}'
    for name in ('ca', 'receiver', 'peer', 'other-peer', 'signer'):
        openssl('genpkey', '-algorithm', 'Ed25519', '-out', name+'.key')
    openssl('req', '-new', '-x509', '-days', '1', '-key', 'ca.key', '-subj', '/CN=fixture-ca',
            '-addext','basicConstraints=critical,CA:TRUE','-addext','keyUsage=critical,keyCertSign,cRLSign',
            '-addext','subjectKeyIdentifier=hash','-out', 'ca.pem')
    for name, usage in [('receiver','serverAuth'), ('peer','clientAuth'), ('other-peer','clientAuth')]:
        openssl('req', '-new', '-key', name+'.key', '-subj', '/CN='+name, '-out', name+'.csr')
        (root/'extensions').write_text('authorityKeyIdentifier=keyid:always\nsubjectKeyIdentifier=hash\nbasicConstraints=CA:FALSE\nkeyUsage=digitalSignature\n'+
                                   'extendedKeyUsage='+usage+'\nsubjectAltName=DNS:'+name+'\n')
        openssl('x509','-req','-in',name+'.csr','-CA','ca.pem','-CAkey','ca.key','-CAcreateserial',
                '-days','1','-extfile','extensions','-out',name+'.pem')
    openssl('pkey','-in','signer.key','-pubout','-out','signer.pub')
    # Synthetic owner mapping provisioned separately from the signed statement/expected file.
    mapping = dict(database_instance=str(uuid.uuid4()), restore_generation=str(uuid.uuid4()),
                   target_id=str(uuid.uuid7()), identity_binding='ab'*32,
                   coordinator_id=str(uuid.uuid7()))
    (root/'reconciled').write_text(json.dumps(mapping))
    fields = {k: mapping[k] for k in ('database_instance', 'restore_generation', 'target_id', 'identity_binding')}
    fields.update(approval_id=str(uuid.uuid4()), registry_consumption_id=str(uuid.uuid4()), scope='fresh-factor-enrollment',
                  journal_reservation_id='AQ',journal_version='Ag')
    now = int(time.time())
    approval = b'ephemeral operator approval fixture'
    (root/'approval').write_bytes(approval)
    (root/'expected').write_text(json.dumps(dict(fields, issuer='fixture-coordinator',key_id='fixture-key',
                                journal_namespace='fixture-security-journal')))
    (root/'gate').write_text('closed\n')
    payload = rfc8785.dumps(dict(fields, statement_type='TankhorRestoreConsumption/v1',
                     claim='worm-reservation-confirmed-then-registry-consumption-committed',
                     issuer='fixture-coordinator',key_id='fixture-key',issued_at=now,expires_at=now+120,
                     approval_sha256=hashlib.sha256(approval).hexdigest()))
    (root/'statement').write_bytes(payload)
    signature = openssl('pkeyutl','-sign','-rawin','-in','statement','-inkey','signer.key')
    target, approval_id = fields['target_id'], fields['approval_id']
    sql(f"INSERT INTO admins(id,phone_key_id,phone_nonce,phone_ciphertext,phone_lookup_digest,eligibility,security_epoch,created_by,created_at) VALUES ('{target}','fixture','x','x',decode('{'cd'*32}','hex'),'deactivated',7,'{uuid.uuid4()}',now())")
    trust = ssl.create_default_context(cafile=str(root/'ca.pem'))
    trust.load_cert_chain(root/'peer.pem',root/'peer.key')
    barrier = threading.Barrier(2,timeout=10)
    expected_stage = {'wrong-peer': b'restore peer refused', 'bad-signature': b'restore statement refused',
                      'wrong-context': b'restore statement refused', 'valid': b'restore application reconciliation required',
                      'wrong-mapping': b'restore mapping refused', 'precommit': b'restore grant refused',
                      'conflict': b'restore grant refused'}

    def submit(probe=None, *, synchronize=False, mapping_file='reconciled'):
        client, server = socket.socketpair()
        # Expose only receiver-side paths, not the signing or coordinator TLS private keys.
        env = dict(PATH=os.environ['PATH'], DATABASE_URL=os.environ['DATABASE_URL'],
                   TANKHOR_RESTORE_GATE=str(root/'gate'), TANKHOR_APPLY_EXPECTED=str(root/'expected'),
                   TANKHOR_APPLY_RECONCILED=str(root/mapping_file),
                   TANKHOR_APPLY_APPROVAL=str(root/'approval'), TANKHOR_APPLY_PEER_CERT=str(root/'peer.pem'),
                   TANKHOR_APPLY_TLS_CA=str(root/'ca.pem'), TANKHOR_APPLY_TLS_CERT=str(root/'receiver.pem'),
                   TANKHOR_APPLY_TLS_KEY=str(root/'receiver.key'), TANKHOR_APPLY_SIGNER_KEY=str(root/'signer.pub'))
        client_trust = trust
        data, sig = payload, signature
        if probe in ('wrong-peer', 'bad-signature', 'wrong-context', 'valid'):
            del env['DATABASE_URL']
        if probe == 'wrong-peer':
            client_trust = ssl.create_default_context(cafile=str(root/'ca.pem'))
            client_trust.load_cert_chain(root/'other-peer.pem',root/'other-peer.key')
        elif probe == 'bad-signature':
            sig = bytes([sig[0]^1])+sig[1:]
        elif probe in ('wrong-context', 'conflict'):
            change = {'restore_generation': str(uuid.uuid4())} if probe == 'wrong-context' else {'issued_at': now-1}
            changed = dict(json.loads(payload), **change)
            data = rfc8785.dumps(changed)
            (root/'altered').write_bytes(data)
            sig = openssl('pkeyutl','-sign','-rawin','-in','altered','-inkey','signer.key')
        with client, server, sp.Popen([sys.argv[1],'restore-apply-stdio'],stdin=server,stdout=server,
                                      stderr=sp.PIPE,env=env) as receiver:
            server.close()
            try:
                client.settimeout(10)
                with client_trust.wrap_socket(client,server_hostname='receiver') as tls:
                    if synchronize: barrier.wait()
                    try:
                        tls.sendall(struct.pack('!I',len(data))+data+sig)
                        with tls.makefile('rb') as link:
                            ack = link.readline(64)
                    except OSError:
                        ack = b''
                    if probe or not ack:
                        rc = receiver.wait(timeout=5)
                        stage = receiver.stderr.read(256).strip()
                        if probe:
                            assert rc and not ack and stage == expected_stage[probe], f'{probe}: expected {expected_stage[probe]!r}, got {stage!r}'
                            print(f'{probe}: {stage.decode()}', flush=True)
                            return
                        assert stage != expected_stage['valid'], 'verified handoff reached application boundary; no committed disposition'
                    assert ack in (b'applied\n',b'already-applied\n'), 'no committed disposition acknowledgement'
                    assert receiver.wait(timeout=5) == 0, 'receiver failed after acknowledging'
                    return ack
            except ssl.SSLCertVerificationError as err:
                raise AssertionError(f'receiver certificate validation failed: {err.verify_message}') from None
            except OSError:
                stage = receiver.communicate(timeout=5)[1]
                if stage.startswith(b'unsupported command'):
                    raise AssertionError('private restore-apply receiver missing before mTLS handshake') from None
                if stage.strip() == b'restore peer refused':
                    raise AssertionError('receiver refused transport at handshake') from None
                raise AssertionError('mTLS handoff failed before disposition observation') from None
            finally:
                if receiver.poll() is None:
                    receiver.kill()
    # The separate enrollment contract needs only one authenticated grant. Return
    # its synthetic mapping to the in-process caller, never the keys or OTP.
    if maintenance_factor is not None:
        assert submit() == b'applied\n'
        assert (root/'gate').read_bytes() == b'closed\n'
        print(json.dumps(dict(mapping, approval_id=approval_id,
                              registry_consumption_id=fields['registry_consumption_id'],
                              digest=hashlib.sha256(payload).hexdigest(),
                              issued_at=now, expires_at=now+120)))
        return

    for case in ('wrong-peer','bad-signature','wrong-context','valid'):
        submit(case)

    def verify_counts(n):
        counts = sql(f"""SELECT (SELECT count(*) FROM restore_apply_dispositions),
           (SELECT count(*) FROM restore_enrollment_grants), (SELECT count(*) FROM audit_log),
           (SELECT count(*) FROM admin_sessions), (SELECT count(*) FROM admins WHERE eligibility='active'),
           (SELECT eligibility FROM admins WHERE id='{target}'), (SELECT security_epoch FROM admins WHERE id='{target}')""")
        assert counts == f'{n}|{n}|{n}|0|0|deactivated|7', f'fresh connection: unexpected state {counts}'
        assert (root/'gate').read_bytes() == b'closed\n'
        print(f'fresh connection: dispositions|grants|events|sessions|active|target|epoch = {counts}', flush=True)

    for key, wrong in [('identity_binding', 'cd'*32), ('target_id', '0194e78f-be20-7000-8000-000000000002'),
                       ('restore_generation', str(uuid.uuid4())), ('database_instance', str(uuid.uuid4()))]:
        (root/'mismatched').write_text(json.dumps(dict(mapping, **{key: wrong})))
        submit('wrong-mapping', mapping_file='mismatched')
        verify_counts(0)

    # A pg_temp trigger would be invisible to the separate receiver. Install a scoped,
    # deferred failure in this disposable DB only. Drop it before the synchronized pair.
    sql("""CREATE CONSTRAINT TRIGGER fixture_restore_reject_commit AFTER INSERT ON audit_log
           DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.action = 'restore_enrollment_granted')
           EXECUTE FUNCTION reject_audit_log_mutation()""", migration)
    try:
        submit('precommit')
        verify_counts(0)
    finally:
        sql('DROP TRIGGER fixture_restore_reject_commit ON audit_log', migration)

    def delivery():
        ack = submit(synchronize=True)
        # Transport wrapper discards only the original commit's response, whichever client
        # received it. The caller inspects durable state rather than retrying to recover it.
        return None if ack == b'applied\n' else ack

    with concurrent.futures.ThreadPoolExecutor(2) as executor:
        outcomes = [executor.submit(delivery) for _ in range(2)]
        assert [future.result() for future in outcomes].count(None) == 1, 'expected one applied and one already-applied'

    def snapshot():
        verify_counts(1)
        row = sql(f"""SELECT to_jsonb(d), to_jsonb(g), to_jsonb(a) FROM restore_apply_dispositions d
            JOIN restore_enrollment_grants g USING (approval_id,target_id)
            JOIN audit_log a ON a.id=d.audit_event_id AND a.subject_id=d.target_id AND a.actor_id=d.coordinator_id
            WHERE d.approval_id='{approval_id}' AND d.target_id='{target}' AND d.coordinator_id='{mapping['coordinator_id']}'
              AND d.restore_generation='{mapping['restore_generation']}' AND d.database_instance='{mapping['database_instance']}'
              AND d.registry_consumption_id='{fields['registry_consumption_id']}' AND a.actor_type='recovery_coordinator'
              AND a.subject_type='admin' AND a.action='restore_enrollment_granted' AND isfinite(g.expires_at)
              AND g.expires_at > now()""")
        assert row, 'disposition, grant, or attributed event does not match independent bindings'
        disposition = json.loads(row.split('|', 1)[0])
        digest = hashlib.sha256(payload).hexdigest()
        assert disposition['statement_digest'] in (digest, '\\x'+digest), 'not the original signed statement digest'
        assert uuid.UUID(disposition['audit_event_id']).version == 7, 'approval must map to an application UUIDv7 event'
        return row

    committed = snapshot()
    submit('conflict')
    assert snapshot() == committed, 'conflicting statement changed committed state or expiry'
    assert submit() == b'already-applied\n', 'later identical delivery did not resolve to original disposition'
    assert snapshot() == committed, 'identical redelivery changed committed state or expiry'


if __name__ == '__main__':
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix='tankhor-private-apply-') as directory:
        exercise(Path(directory), sys.argv[2] if len(sys.argv) == 3 else None)
