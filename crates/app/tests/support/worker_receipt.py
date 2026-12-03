"""T474: terminate the receiver after its receipt; only the replacement worker may submit."""
import http.client
import contextlib
import http.server
import json
import os
from pathlib import Path
import re
import selectors
import subprocess
import sys
import tempfile
import threading
import urllib.parse

submitted = threading.Event()
uncertain = sys.argv[2] == 'uncertain'
restore_pair = sys.argv[2] == 'restore-pair'
owner_url = os.environ.pop('SNAPSHOT_OWNER_URL', None)
restored_owner = os.environ.pop('RESTORED_OWNER_URL', None)
restored_runtime = os.environ.pop('RESTORED_RUNTIME_URL', None)
entered = threading.Event()
release = threading.Event()
duplicate = threading.Event()
attempts = []
lock = threading.Lock()


def pg_environment(url):
    db = urllib.parse.urlsplit(url)
    return dict(os.environ, PGHOST=db.hostname, PGPORT=str(db.port),
                PGDATABASE=db.path.lstrip('/'), PGUSER=db.username,
                PGPASSWORD=urllib.parse.unquote(db.password))


class Provider(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        with lock:
            attempts.append(self.path)
            if len(attempts) > 1:
                duplicate.set()
        fields = urllib.parse.parse_qs(self.rfile.read(int(self.headers['Content-Length'])).decode())
        assert self.path.endswith('/verify/lookup.json')
        assert re.fullmatch(r'\d{6}', fields['token'][0])
        assert fields['receptor'] == ['+989120000001']
        if uncertain:
            entered.set()
            release.wait(12)
            return
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"return":{"status":200}}')
        submitted.set()


with http.server.ThreadingHTTPServer(('127.0.0.1', 0), Provider) as vendor:
    url = 'http://127.0.0.1:' + str(vendor.server_port)
    origin = 'https://console.example.test'
    env = dict(os.environ, TANKHOR_ENV='development', TANKHOR_ADAPTERS='real',
               TANKHOR_HTTP_BIND='127.0.0.1:0', TANKHOR_HTTP_MAX_BODY_BYTES='65536',
               TANKHOR_HTTP_MAX_INFLIGHT='16', TANKHOR_AUTH_ENCRYPTION_KEY='07' * 32,
               TANKHOR_AUTH_KEY_ID='fixture', TANKHOR_RP_ID='console.example.test',
               TANKHOR_AUTH_ORIGIN=origin, TANKHOR_KAVENEGAR_URL=url,
               TANKHOR_KAVENEGAR_KEY='fixture', TANKHOR_KAVENEGAR_TEMPLATE='admin',
               TANKHOR_SMS_IR_URL=url, TANKHOR_SMS_IR_KEY='fixture', TANKHOR_SMS_IR_TEMPLATE='1',
               TANKHOR_SMS_IR_PARAMETER='code', TANKHOR_SMS_TIMEOUT_SECONDS='3',
               TANKHOR_OTP_MAX_ATTEMPTS='3', TANKHOR_OTP_INTAKE_CAPACITY='16')
    env.update(json.loads(Path(__file__).with_name('identity-env.json').read_text()))
    for name in ('OTP', 'PRIMARY_PROOF', 'CEREMONY', 'ENROLLMENT', 'SESSION_IDLE', 'SESSION_ABSOLUTE'):
        env['TANKHOR_' + name + '_TTL_SECONDS'] = '300'
    for name in ('SUBJECT_RATE', 'ORIGIN_RATE'):
        env['TANKHOR_' + name + '_MAX_ATTEMPTS'] = '3'
        env['TANKHOR_' + name + '_WINDOW_SECONDS'] = '300'
    args = dict(stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=15, check=True)
    subprocess.run([sys.argv[1], 'provision-admin', '--operator-id',
                    '019a53a0-0000-7000-8000-000000000099', '--owner-authorized'],
                   env=dict(env, TANKHOR_BOOTSTRAP_PHONE='+989120000001'), **args)
    thread = threading.Thread(target=vendor.serve_forever)
    thread.start()
    try:
        with subprocess.Popen([sys.argv[1], 'serve'], env=env, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL, text=True) as server:
            try:
                with selectors.DefaultSelector() as ready:
                    ready.register(server.stdout, selectors.EVENT_READ)
                    assert ready.select(10), 'listener startup timed out'
                    line = server.stdout.readline().strip()
                assert line.startswith('TANKHOR_LISTENING ')
                conn = http.client.HTTPConnection(line.split()[1], timeout=5)
                conn.request('GET', '/console/sign-in?lang=en&purpose=addition')
                page = conn.getresponse()
                assert page.status == 200
                cookie = page.getheader('Set-Cookie').split(';')[0]
                csrf = re.search(r'name="csrf_token" value="([^"]+)"', page.read().decode())[1]
                conn.request('POST', '/console/sign-in/request-code', urllib.parse.urlencode(dict(
                    csrf_token=csrf, phone='+989120000001', purpose='addition')), {
                    'Origin': origin, 'Cookie': cookie, 'Content-Type':'application/x-www-form-urlencoded'})
                receipt = conn.getresponse()
                assert receipt.status == 303 and receipt.getheader('Cache-Control') == 'no-store'
                assert not submitted.is_set(), 'HTTP receipt waited for delivery'
                conn.close()
            finally:
                server.kill()
        with contextlib.ExitStack() as stack:
            if restore_pair:
                # The identical rows (including the protected request) are copied
                # before either worker can send. Keep data off disk and credentials
                # out of arguments and application children.
                snapshot = subprocess.run(['pg_dump', '--format=plain', '--no-owner', '--schema=public'],
                    env=pg_environment(owner_url), stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL, check=True, timeout=15).stdout
                # PG18 dump clients emit this session setting, which PG16 lacks.
                # Keep the complete schema, grants, data and post-data constraints.
                snapshot = snapshot.replace(b'\nSET transaction_timeout = 0;\n', b'\n', 1)
                # The newly provisioned database already owns an empty public
                # schema. Keep its subsequent ACL statements from the dump.
                snapshot = snapshot.replace(b'\nCREATE SCHEMA public;\n', b'\n', 1)
                restore = subprocess.run(['psql', '-X', '-q', '-v', 'ON_ERROR_STOP=1'],
                    env=pg_environment(restored_owner), input=snapshot, timeout=15,
                    stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
                if restore.returncode:
                    for diagnostic in (b'unrecognized configuration parameter', b'already exists',
                                       b'permission denied', b'violates foreign key constraint'):
                        if diagnostic in restore.stderr:
                            raise AssertionError('snapshot setup: ' + diagnostic.decode())
                    raise AssertionError('snapshot setup: restore failed')
                del snapshot
            def start_worker():
                child = stack.enter_context(subprocess.Popen([sys.argv[1], 'worker'], env=env,
                                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
                stack.callback(lambda: child.kill() if child.poll() is None else None)
                return child
            workers = [start_worker()]
            if uncertain:
                workers.append(start_worker())
                assert entered.wait(6), 'no worker reached the controlled provider'
                for w in workers:
                    w.kill()
                    w.wait(5)
                release.set()
                resumed = start_worker()
                assert not duplicate.wait(3), 'uncertain submission was repeated'
                assert resumed.poll() is None, 'replacement worker did not stay operational'
                assert len(attempts) == 1
            else:
                assert submitted.wait(6), 'worker did not submit the committed enrollment request'
                if restore_pair:
                    workers[0].kill()
                    workers[0].wait(6)
                    with tempfile.TemporaryDirectory() as gate:
                        # Operator-owned outside this database. A closed gate must
                        # prevent a worker from starting even with valid DB access.
                        marker = os.path.join(gate, 'restore.closed')
                        with open(marker, 'x', encoding='ascii') as f:
                            f.write('closed\n')
                        restored_env = dict(env, DATABASE_URL=restored_runtime,
                                            TANKHOR_RESTORE_GATE=marker,
                                            TANKHOR_KAVENEGAR_URL='http://127.0.0.1:0',
                                            TANKHOR_SMS_IR_URL='http://127.0.0.1:0')
                        blocked = stack.enter_context(subprocess.Popen([sys.argv[1], 'worker'],
                            env=restored_env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
                        stack.callback(lambda: blocked.kill() if blocked.poll() is None else None)
                        try:
                            assert blocked.wait(5) != 0, 'closed-gate worker accepted startup'
                        except subprocess.TimeoutExpired:
                            raise AssertionError('restored worker did not refuse closed-gate startup') from None
                        assert not duplicate.is_set(), 'restored snapshot was submitted'
    finally:
        release.set()
        vendor.shutdown()
        thread.join()
