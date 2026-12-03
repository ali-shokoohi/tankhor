//! T468: delivered Console executable, isolated from external services.
#![cfg(feature = "dev-fakes")]

mod support {
    pub mod network_sandbox;
}

use std::process::Stdio;
use support::network_sandbox::OutboundNetworkSandbox;

#[test]
fn fake_console_serve_needs_no_database_minio_or_vendor() {
    run_scenario("management");
}

#[test]
fn direct_listener_accepts_browser_form_with_socket_peer_context() {
    run_scenario("direct-peer");
}

#[test]
fn production_serve_requires_one_canonical_https_origin() {
    run_scenario("origin-policy");
}

#[test]
fn production_listener_requires_open_external_restore_gate() {
    run_scenario("restore-policy");
}

#[test]
fn production_requires_explicit_trusted_ingress_before_listening() {
    run_scenario("ingress-policy");
}

#[tokio::test]
async fn unseeded_console_health_tracks_the_actual_management_registry() {
    use admin::application::seed_foundation::{SeedFoundation, SeedFoundationInput};
    use admin::ports::health_probe::ProbeReadiness;
    use app::composition::compose_console;
    let config = app::config::AppConfig::from_pairs([
        ("TANKHOR_ENV", "development"),
        ("TANKHOR_ADAPTERS", "fake"),
    ])
    .unwrap();
    let (foundation, access) = compose_console(&config).unwrap();
    let health = foundation.health_probe();
    let services = access.services();
    assert_eq!(health.check().await.unwrap(), ProbeReadiness::Unseeded);
    SeedFoundation {
        uow: &*services.uow,
        settings: &*services.settings,
        flags: &*services.flags,
        audit: &*services.audit,
        clock: &*services.clock,
        ids: &*services.ids,
    }
    .execute(SeedFoundationInput {
        system: services.ids.next_admin_id().await.unwrap(),
        operation: services.ids.next_audit_id().await.unwrap(),
    })
    .await
    .unwrap();
    assert_eq!(health.check().await.unwrap(), ProbeReadiness::Ready);
}

fn run_scenario(scenario: &str) {
    let sandbox = OutboundNetworkSandbox::prepare_verified()
        .expect("verify network isolation before testing delivered behavior");
    let output = sandbox
        .command(
            "python3",
            &["-c", CONSOLE_SCENARIO, env!("CARGO_BIN_EXE_app"), scenario],
        )
        .env_clear()
        .env("PATH", std::env::var_os("PATH").expect("tool PATH"))
        .env(
            "IDENTITY_FIXTURE_ENV",
            include_str!("support/identity-env.json"),
        )
        .stdin(Stdio::null())
        .output()
        .expect("launch verified sandbox");
    assert!(
        output.status.success(),
        "sandboxed Console scenario failed ({}):\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

const CONSOLE_SCENARIO: &str = r#"
import html.parser
import copy
import http.client
import http.cookiejar
import json
import os
import selectors
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request

class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None

class Forms(html.parser.HTMLParser):
    def __init__(self, markup):
        super().__init__()
        self.forms = {}
        self.current = None
        self.feed(markup)
    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == 'form':
            self.current = attrs.get('action')
            self.forms[self.current] = {}
        if tag == 'input' and self.current and 'name' in attrs:
            self.forms[self.current][attrs['name']] = attrs.get('value', '')
    def handle_endtag(self, tag):
        if tag == 'form':
            self.current = None

env = {
    'PATH': os.environ['PATH'], 'TANKHOR_ENV': 'development', 'TANKHOR_ADAPTERS': 'fake',
    'TANKHOR_HTTP_BIND': '127.0.0.1:0', 'TANKHOR_HTTP_MAX_BODY_BYTES': '65536',
    'TANKHOR_HTTP_MAX_INFLIGHT': '32',
}
if sys.argv[2] == 'management':
    env['TANKHOR_LOCAL_FIXTURE'] = 'enrolled-totp'
    env['TANKHOR_FIXTURE_OPERATOR_ID'] = '019a53a0-0000-7000-8000-000000000099'
if sys.argv[2] in ('origin-policy', 'ingress-policy', 'restore-policy'):
    # Only validate startup, with lazy loopback storage and synthetic operator configuration.
    env.update(TANKHOR_ENV='production', TANKHOR_ADAPTERS='real',
        DATABASE_URL='postgresql://fixture@127.0.0.1:1/fixture',
        TANKHOR_AUTH_ENCRYPTION_KEY='07' * 32, TANKHOR_AUTH_KEY_ID='fixture',
        TANKHOR_RP_ID='console.example.test', TANKHOR_AUTH_ORIGIN='https://console.example.test',
        TANKHOR_KAVENEGAR_URL='https://127.0.0.1', TANKHOR_KAVENEGAR_KEY='fixture',
        TANKHOR_KAVENEGAR_TEMPLATE='admin', TANKHOR_SMS_IR_URL='https://127.0.0.1',
        TANKHOR_SMS_IR_KEY='fixture', TANKHOR_SMS_IR_TEMPLATE='1', TANKHOR_SMS_IR_PARAMETER='code',
        TANKHOR_SMS_TIMEOUT_SECONDS='2', TANKHOR_OTP_MAX_ATTEMPTS='3',
        TANKHOR_OTP_INTAKE_CAPACITY='16')
    env.update(json.loads(os.environ['IDENTITY_FIXTURE_ENV']))
    for name in ('OTP', 'PRIMARY_PROOF', 'CEREMONY', 'ENROLLMENT', 'SESSION_IDLE', 'SESSION_ABSOLUTE'):
        env['TANKHOR_' + name + '_TTL_SECONDS'] = '300'
    for name in ('SUBJECT_RATE', 'ORIGIN_RATE'):
        env['TANKHOR_' + name + '_MAX_ATTEMPTS'] = '3'
        env['TANKHOR_' + name + '_WINDOW_SECONDS'] = '300'
    cases = [(None, True), (env['TANKHOR_AUTH_ORIGIN'], True), ('https://other.example.test', False)]
    variable = 'TANKHOR_HTTP_ORIGIN'
    gate = tempfile.NamedTemporaryFile()
    gate.write(b'open\n')
    gate.flush()
    env['TANKHOR_RESTORE_GATE'] = gate.name
    if sys.argv[2] == 'ingress-policy':
        variable = 'TANKHOR_TRUSTED_PROXY_IPS'
        cases = [(None, False), ('', False), ('0.0.0.0/0', False), ('::', False),
                 ('127.0.0.1,::ffff:127.0.0.1', False), ('127.0.0.1,::1', True)]
    else:
        env['TANKHOR_TRUSTED_PROXY_IPS'] = '127.0.0.1'
    if sys.argv[2] == 'restore-policy':
        variable = 'TANKHOR_RESTORE_GATE'
        del env[variable]
        closed = tempfile.NamedTemporaryFile()
        closed.write(b'closed\n')
        closed.flush()
        cases = [(None, False), (gate.name + '.missing', False), (closed.name, False), (gate.name, True)]
    for override, should_start in cases:
        configured = dict(env)
        if override is not None:
            configured[variable] = override
        with subprocess.Popen([sys.argv[1], 'serve'], env=configured, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, text=True) as server:
            try:
                with selectors.DefaultSelector() as poll:
                    poll.register(server.stdout, selectors.EVENT_READ)
                    assert poll.select(10), 'timed out checking origin configuration'
                    line = server.stdout.readline().strip()
                    started = line.startswith('TANKHOR_LISTENING ')
                assert started == should_start, f'{variable}: expected startup={should_start}, got {started}'
                if started and sys.argv[2] == 'ingress-policy':
                    for source, fields, expected in [
                        ('127.0.0.1', ['127.0.0.2'], 200), ('127.0.0.1', ['::1'], 200),
                        ('127.0.0.1', [], 403), ('127.0.0.2', ['127.0.0.2'], 403),
                        ('127.0.0.1', ['127.0.0.2', '127.0.0.2'], 403),
                        ('127.0.0.1', ['127.0.0.1,127.0.0.2'], 403),
                        ('127.0.0.1', ['not-an-address'], 403)]:
                        conn = http.client.HTTPConnection(line.split(' ', 1)[1], timeout=3, source_address=(source, 0))
                        conn.putrequest('GET', '/console/sign-in')
                        for field in fields:
                            conn.putheader('X-Real-IP', field)
                        conn.endheaders()
                        response = conn.getresponse()
                        assert response.status == expected, f'ingress: expected {expected}, got {response.status}'
                        conn.close()
                if not should_start:
                    assert server.wait(timeout=3) != 0
            finally:
                server.terminate()
    sys.exit(0)
child = subprocess.Popen([sys.argv[1], 'serve'], env=env,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
try:
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout, selectors.EVENT_READ)
        assert selector.select(10), 'executable did not announce its listener'
        line = child.stdout.readline().strip()
    assert line.startswith('TANKHOR_LISTENING '), 'executable failed to start'
    origin = 'http://' + line.split(' ', 1)[1]
    jar = http.cookiejar.CookieJar()
    client = urllib.request.build_opener(
        urllib.request.ProxyHandler({}), urllib.request.HTTPCookieProcessor(jar), NoRedirect())
    def request(path, fields=None, supplied_origin=None):
        assert path.startswith('/') and not path.startswith('//'), 'local routing only'
        data = None if fields is None else urllib.parse.urlencode(fields).encode()
        headers = {'Accept': 'text/html'} if fields is None else {'Origin': supplied_origin or origin}
        req = urllib.request.Request(origin + path, data=data, headers=headers)
        try:
            response = client.open(req, timeout=5)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            return response.status, response.headers, response.read().decode()

    status, headers, markup = request('/console/sign-in?lang=en')
    assert status == 200, f'delivered sign-in page: expected 200, got {status}'
    assert 'no-store' in headers.get('Cache-Control', '')
    csp = headers.get('Content-Security-Policy', '')
    assert "script-src 'self'" in csp and "'unsafe-inline'" not in csp

    # Delivered management must be mounted and protected, even before sign-in.
    def require_sign_in(path):
        status, headers, body = request(path)
        assert status == 307, f'{path}: expected temporary sign-in redirect, got {status}'
        location = urllib.parse.urlsplit(headers['Location'])
        assert not location.scheme and not location.netloc and not location.fragment
        assert location.path == '/console/sign-in'
        assert urllib.parse.parse_qs(location.query) == {'return': [path]}
        assert headers['Cache-Control'] == 'no-store' and body == ''
    if sys.argv[2] == 'management':
        for path in ('/console/settings', '/console/flags', '/console/audit'):
            require_sign_in(path)
        resource = '019a53a0-0000-7000-8000-000000000099'
        for group in ('publications', 'versions'):
            require_sign_in(f'/console/{group}/{resource}')
        for path in ('/console/preferences', f'/console/changes/{resource}/approve',
                     f'/console/changes/{resource}/publish', f'/console/changes/{resource}/schedule-publish',
                     f'/console/versions/{resource}/rollback'):
            status, _, _ = request(path, {})
            assert status == 403, f'{path}: missing CSRF must be denied, got {status}'
    status, _, _ = request('/api/v1/settings')
    assert status == 404, 'undelivered JSON management must remain inaccessible'

    form = Forms(markup).forms['/console/sign-in/request-code']
    assert form.get('csrf_token'), 'sign-in must issue a real form token'
    form['phone'] = '+989120000001'
    invalid = dict(form, csrf_token='invalid')
    status, _, _ = request('/console/sign-in/request-code', invalid)
    assert status == 403, 'invalid CSRF must be denied'
    status, _, _ = request('/console/sign-in/request-code', form, 'https://untrusted.example')
    assert status == 403, 'untrusted Origin must be denied'
    status, headers, _ = request('/console/sign-in/request-code', form)
    assert status == 303, f'legitimate OTP request: expected 303, got {status}'
    location = headers.get('Location', '')
    assert urllib.parse.urlsplit(location).path == '/console/sign-in/verify-code'
    status, headers, markup = request(location)
    assert status == 200, f'OTP continuation page: expected 200, got {status}'
    assert 'no-store' in headers.get('Cache-Control', '')
    verification = Forms(markup).forms['/console/sign-in/verify-code']
    assert verification.get('csrf_token') and 'code' in verification
    assert verification['code'] == '', 'OTP values must never be reflected'
    if sys.argv[2] == 'direct-peer':
        sys.exit(0)
    require_sign_in('/console/settings')
    # Await the local fixture's worker independently of the HTTP receipt.
    # This signal contains no phone, code, identity, outcome or work ID.
    with selectors.DefaultSelector() as poll:
        poll.register(child.stdout, selectors.EVENT_READ)
        assert poll.select(5), 'local worker did not process its fixture intent'
        assert child.stdout.readline().strip() == 'TANKHOR_FIXTURE_WORKER_TURN'
    verification.update(phone=form['phone'], code='987002')
    status, headers, _ = request('/console/sign-in/verify-code', verification)
    assert status == 303, f'fixture primary verification: expected 303, got {status}'
    assert not any(c.name == 'tankhor_dev_admin_session' for c in jar)
    factor_page = headers['Location']
    require_sign_in('/console/settings')
    status, headers, markup = request(factor_page)
    assert status == 200 and headers['Cache-Control'] == 'no-store'
    factor = Forms(markup).forms['/console/sign-in/totp']
    factor['code'] = '654322'
    status, headers, _ = request('/console/sign-in/totp', factor)
    assert status == 303, f'fixture second factor: expected 303, got {status}'
    assert any(c.name == 'tankhor_dev_admin_session' for c in jar)
    for path in ('/console/settings', '/console/flags', '/console/audit'):
        status, _, markup = request(path)
        assert status == 200 and '<main' in markup, f'{path}: expected protected page, got {status}'
        if path == '/console/flags':
            expected = {'partner_widget_api', 'percentage_rollout', 'per_user_usage_limits',
                        'ticketing', 'external_notifications', 'paid_share_billing'}
            import re
            rows = re.findall(r'data-flag-key="([a-z_]+)" data-flag-state="([a-z]+)"', markup)
            assert len(rows) == 6 and set(rows) == {(key, 'off') for key in expected}
            assert markup.count('data-flag-readiness="not_delivered"') == 6
    signed_in = copy.copy(next(c for c in jar if c.name == 'tankhor_dev_admin_session'))
    status, _, _ = request('/console/sign-out', {'csrf_token': factor['csrf_token']})
    assert status == 303, f'expected successful sign-out, got {status}'
    jar.set_cookie(signed_in)
    status, headers, markup = request('/console/settings')
    assert status in (401, 403) and headers['Cache-Control'] == 'no-store'
    assert 'upload_max_mb' not in markup, 'revoked session must not disclose settings'
finally:
    child.terminate()
    try:
        child.wait(timeout=5)
    except subprocess.TimeoutExpired:
        child.kill()
        child.wait(timeout=5)
"#;
