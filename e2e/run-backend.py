"""Launch one Playwright backend in a private loopback-only network namespace."""
import contextlib
import base64
import hashlib
import os
from pathlib import Path
import shutil
import signal
import socket
import socketserver
import subprocess as sp
import sys
import tempfile
import threading
import time
import urllib.parse
import uuid

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / 'target/debug'


@contextlib.contextmanager
def relay(*args):
    child = sp.Popen(['socat', *args], start_new_session=True)
    try:
        yield child
    finally:
        # Terminate forked relay connections even if the listener already exited.
        with contextlib.suppress(ProcessLookupError):
            os.killpg(child.pid, signal.SIGTERM)
        child.wait(timeout=5)


@contextlib.contextmanager
def test_databases(work, pg, template):
    # One connection from withConsole allocates one pristine database. The
    # socket takes no arguments; only this outer process has fixture-admin access.
    with contextlib.ExitStack() as databases:
        class Allocate(socketserver.BaseRequestHandler):
            def handle(self):
                name = 'tankhor_browser_' + uuid.uuid4().hex
                sp.run(['createdb', '--owner=tankhor_fixture_migration',
                        '--template', template, name], env=pg, check=True)
                databases.callback(sp.run, ['dropdb', '--force', name], env=pg, check=True)
                self.request.sendall(name.encode('ascii'))

        with socketserver.UnixStreamServer(str(work / 'allocate.sock'), Allocate) as server:
            thread = threading.Thread(target=server.serve_forever)
            thread.start()
            try:
                yield
            finally:
                server.shutdown()
                thread.join()


def run(project, work):
    # Do not pass operator credentials, proxy settings or developer HOME to Chromium.
    env = dict(PATH=os.environ['PATH'], HOME=str(work), TMPDIR=str(work),
               PLAYWRIGHT_BROWSERS_PATH='/tmp/opencode/tankhor-pw-browsers',
               E2E_PROJECT=project, E2E_APP=str(work / 'app'),
               E2E_RESTORE_APP=str(work / ('app' if project == 'fake' else 'restore-app')))
    if os.environ.get('E2E_JOURNEY') in ('J5_foundation_safe_change_and_recovery', 'browser_dialog_returns_focus_without_traps', 'publication_fallback','rendered_console_text_and_focus_meet_unrounded_contrast','console_reflows_without_clipping_at_supported_viewports','authenticated_editor_preference_handoff','console_locale_theme_keyboard_and_axe_matrix','swagger_initializes_under_strict_csp_without_external_requests','no_js_totp_and_no_htmx_management','identity_fixture_isolated_receivers_and_teardown','identity_signin','identity_sessions','identity_settings','identity_accessibility','restore_fixture_establishes_two_valid_browsers_then_freezes_deadline','identity_lifecycle'):
        env['E2E_JOURNEY'] = os.environ['E2E_JOURNEY']
    with contextlib.ExitStack() as resources:
        host = 'localhost' if project == 'real' else 'console.example.test'
        if project in ('fake', 'real'):
            sp.run(['openssl','req','-x509','-newkey','rsa:2048','-nodes','-days','1',
                    '-subj',f'/CN={host}','-addext',f'subjectAltName=DNS:{host}',
                    '-keyout',work/'tls.key','-out',work/'tls.crt'],check=True,stderr=sp.DEVNULL)
            pub = sp.check_output(['openssl','pkey','-in',work/'tls.key','-pubout','-outform','DER'])
            env['E2E_TLS_SPKI'] = base64.b64encode(hashlib.sha256(pub).digest()).decode()
        if project == 'real':
            url = urllib.parse.urlsplit(os.environ['DATABASE_URL'])
            assert url.hostname in ('127.0.0.1', 'localhost') and url.port
            db = 'tankhor_browser_' + uuid.uuid4().hex
            pg = dict(PATH=env['PATH'], PGHOST=url.hostname, PGPORT=str(url.port),
                      PGUSER=url.username, PGPASSFILE=os.environ['PGPASSFILE'])
            sp.run(['createdb', '--owner=tankhor_fixture_migration', db], env=pg, check=True)
            resources.callback(sp.run, ['dropdb', '--force', db], env=pg, check=True)
            for role in ('migration', 'runtime'):
                password = (Path(pg['PGPASSFILE']).parent / role).read_text().strip()
                value = f'postgresql://tankhor_fixture_{role}:{urllib.parse.quote(password,safe="")}@127.0.0.1:16432/{db}'
                if role == 'migration':
                    sp.run([env['E2E_APP'], 'migrate'], env=dict(PATH=env['PATH'],
                        TANKHOR_ENV='development', TANKHOR_ADAPTERS='real',
                        TANKHOR_MIGRATION_DATABASE_URL=value.replace(':16432/',f':{url.port}/')),
                        check=True)
                else:
                    # Backend helper reads the protected file; no passwords in argv.
                    (work / 'runtime').write_text(value.rsplit('/', 1)[0] + '/')
            resources.enter_context(test_databases(work, pg, db))
            sock = work / 'pg.sock'
            child = resources.enter_context(relay(f'UNIX-LISTEN:{sock},fork,mode=0600',
                                                  f'TCP4:127.0.0.1:{url.port}'))
            for _ in range(100):
                if sock.is_socket(): break
                assert child.poll() is None
                time.sleep(.02)
            assert sock.is_socket()
        return sp.run(['unshare','-Urn',sys.executable,__file__,'inner',project],
                      cwd=ROOT/'e2e',env=env).returncode


def inner(project):
    sp.run(['ip','link','set','lo','up'],check=True)
    assert socket.if_nameindex() == [(1,'lo')], 'expected isolated loopback namespace'
    for family, addr in [(socket.AF_INET, ('198.51.100.1',443)),
                         (socket.AF_INET6, ('2001:db8::1',443))]:
        with socket.socket(family) as probe:
            probe.settimeout(.5)
            assert probe.connect_ex(addr) != 0, 'outbound route is available'
    with contextlib.ExitStack() as stack:
        if project == 'real':
            child = stack.enter_context(relay('TCP4-LISTEN:16432,bind=127.0.0.1,reuseaddr,fork',
                                               'UNIX-CONNECT:'+os.environ['HOME']+'/pg.sock'))
            for _ in range(100):
                try:
                    with socket.create_connection(('127.0.0.1',16432),.2): break
                except OSError:
                    assert child.poll() is None
                    time.sleep(.02)
            else: raise RuntimeError('database relay startup failed')
        # Failure snapshots can include rendered forms. Keep all runner artifacts
        # in the mode-0700 disposable directory, including on assertion failure.
        args = ['node','node_modules/playwright/cli.js','test','--project='+project,
                '--output',str(Path(os.environ['HOME'])/'results')]
        if os.environ.get('E2E_JOURNEY') == 'J5_foundation_safe_change_and_recovery':
            args += ['admin-foundation.spec.ts', '--grep', 'J5_foundation_safe_change_and_recovery$']
        elif os.environ.get('E2E_JOURNEY') == 'browser_dialog_returns_focus_without_traps':
            args += ['browser_focus.spec.ts', '--grep', 'browser_dialog_returns_focus_without_traps$']
        elif os.environ.get('E2E_JOURNEY') == 'publication_fallback':
            args += ['browser_focus.spec.ts', '--grep', 'publication_fallback_without_']
        elif os.environ.get('E2E_JOURNEY') == 'rendered_console_text_and_focus_meet_unrounded_contrast':
            args += ['browser_contrast.spec.ts']
        elif os.environ.get('E2E_JOURNEY') == 'console_reflows_without_clipping_at_supported_viewports':
            args += ['browser_reflow.spec.ts']
        elif os.environ.get('E2E_JOURNEY') == 'identity_fixture_isolated_receivers_and_teardown':
            args += ['setup/identity-fixture.spec.ts']
        elif os.environ.get('E2E_JOURNEY') == 'identity_signin':
            args += ['identity_signin.spec.ts']
        elif os.environ.get('E2E_JOURNEY') == 'identity_sessions':
            args += ['identity_sessions.spec.ts']
        elif os.environ.get('E2E_JOURNEY') == 'identity_settings':
            args += ['identity_settings.spec.ts']
        elif os.environ.get('E2E_JOURNEY') == 'identity_accessibility':
            args += ['identity_accessibility.spec.ts']
        elif os.environ.get('E2E_JOURNEY') == 'restore_fixture_establishes_two_valid_browsers_then_freezes_deadline':
            args += ['identity_restore_setup.spec.ts']
        elif os.environ.get('E2E_JOURNEY') == 'identity_lifecycle':
            args += ['identity_lifecycle.spec.ts']
        elif os.environ.get('E2E_JOURNEY') in ('authenticated_editor_preference_handoff','console_locale_theme_keyboard_and_axe_matrix','swagger_initializes_under_strict_csp_without_external_requests','no_js_totp_and_no_htmx_management'):
            args += ['accessibility.spec.ts', '--grep', os.environ['E2E_JOURNEY']+'$']
        return sp.run(args,check=False).returncode


if __name__ == '__main__':
    os.umask(0o077)
    if sys.argv[1] == 'inner': sys.exit(inner(sys.argv[2]))
    if sys.argv[1] == 'owned': sys.exit(run('real',Path(sys.argv[2])))
    project = sys.argv[1]
    if project not in ('fake','real'): raise SystemExit('expected fake or real')
    with tempfile.TemporaryDirectory(prefix='tankhor-e2e-') as directory:
        work = Path(directory)
        cargo = ['cargo','build','--locked','-p','app','--bin','app']
        sp.run(cargo + (['--features','dev-fakes'] if project=='fake' else []),cwd=ROOT,check=True)
        shutil.copy2(BIN/'app',work/'app')
        if project=='real':
            sp.run(cargo + ['--features','dev-fakes'],cwd=ROOT,check=True)
            shutil.copy2(BIN/'app',work/'restore-app')
            sp.run(['cargo','build','--locked','-p','testkit','--bin','fixture-runner'],cwd=ROOT,check=True)
            sys.exit(sp.run([BIN/'fixture-runner','run-child',sys.executable,__file__,'owned',work],cwd=ROOT).returncode)
        sys.exit(run(project,work))
