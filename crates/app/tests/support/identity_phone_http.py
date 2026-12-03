# T077/T078: phone-change and reviewed-support journeys over HTTP against the composed
# real-mode app on a disposable database, with loopback provider receivers capturing
# the ACTUAL delivered digits. No real SMS, no external services.
import base64
import hashlib
import hmac
import json
import os
import re
import selectors
import struct
import subprocess
import sys
import time
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread
from urllib.parse import parse_qs, urlencode

BIN = sys.argv[1]
JOURNEY = sys.argv[3]
ORIGIN = "https://console.example.test"
ADMIN_PHONE = "+989120000001"
sent = []  # (phone, code) for every accepted provider submission
deliveries = 0  # total provider POSTs, kept only for sanitized diagnostics


class Receiver(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        raw = self.rfile.read(int(self.headers["Content-Length"]))
        global deliveries
        deliveries += 1
        if self.path.endswith("/verify/lookup.json"):
            form = parse_qs(raw.decode())
            sent.append((form["receptor"][0], form["token"][0]))
            status, payload = 200, json.dumps({"return": {"status": 200}}).encode()
        elif self.path == "/v1/send/verify":
            body = json.loads(raw)
            sent.append((body["mobile"], body["parameters"][0]["value"]))
            status, payload = 200, json.dumps({"status": 1, "data": {"messageId": 123}}).encode()
        else:
            status, payload = 404, b"{}"
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(payload)


class Jar:
    def __init__(self):
        self.cookies = {}

    def header(self):
        return "; ".join(f"{k}={v}" for k, v in self.cookies.items())

    def store(self, headers):
        for name, value in headers:
            if name.lower() == "set-cookie":
                name_part, value_part = value.split(";", 1)[0].split("=", 1)
                if value_part:
                    self.cookies[name_part] = value_part
                else:
                    self.cookies.pop(name_part, None)

    def bearer_seen(self):
        return any("tankhor_user_session" in name for name in self.cookies)


def request(jar, address, path, fields=None, hx=False, origin=ORIGIN, method=None):
    headers = {"Accept-Language": "en"}
    if jar.cookies:
        headers["Cookie"] = jar.header()
    if fields is not None:
        headers["Origin"] = origin
        headers["Content-Type"] = "application/x-www-form-urlencoded"
    if hx:
        headers["HX-Request"] = "true"
    conn = HTTPConnection(address, timeout=10)
    try:
        conn.request(
            method or ("GET" if fields is None else "POST"),
            path,
            None if fields is None else urlencode(fields),
            headers,
        )
        reply = conn.getresponse()
        body = reply.read().decode()
        jar.store(reply.getheaders())
        return reply.status, reply.getheaders(), body
    finally:
        conn.close()


def follow(jar, address, status, headers, page):
    """Mirror the browser: a 303 answers with the page at its Location."""
    while status == 303:
        location = next((v for k, v in headers if k.lower() == "location"), None)
        if not location:
            break
        status, headers, page = request(jar, address, location)
    return status, page


def post(jar, address, path, fields, hx=False):
    return follow(jar, address, *request(jar, address, path, fields, hx))


def forms(html):
    from html.parser import HTMLParser

    class Collector(HTMLParser):
        def __init__(self):
            super().__init__()
            self.current = None
            self.by_action = {}

        def handle_starttag(self, tag, attributes):
            attrs = dict(attributes)
            if tag == "form":
                self.current = attrs.get("action", "")
                self.by_action.setdefault(self.current, {})
            elif tag in ("input", "select") and self.current is not None:
                name = attrs.get("name")
                if name:
                    self.by_action[self.current].setdefault(name, attrs.get("value", ""))

    collector = Collector()
    collector.feed(html)
    return collector.by_action


def fill(page, action, values):
    fields = dict(forms(page).get(action, {}))
    assert fields, f"no form action={action} on page"
    for key, value in values.items():
        if key in fields:
            fields[key] = value
        else:
            hits = [name for name in fields if key in name]
            if hits:
                for name in hits:
                    fields[name] = value
            else:
                fields[key] = value
    return fields


def code_for(phone):
    matches = [code for sent_phone, code in sent if sent_phone.endswith(phone[-9:])]
    assert matches, f"no code reached the loopback receiver for {phone}"
    return matches[-1]


def code_count(phone):
    return sum(1 for sent_phone, _ in sent if sent_phone.endswith(phone[-9:]))


def wait_for_code(phone, before):
    # Console OTPs are delivered by the application worker after durable intake,
    # unlike end-user sends which dispatch inline. Wait for a NEW submission.
    deadline = time.time() + 20
    while time.time() < deadline:
        matches = [code for sent_phone, code in sent if sent_phone.endswith(phone[-9:])]
        if len(matches) > before:
            return matches[-1]
        time.sleep(0.05)
    sys.exit(f"BLOCKED no new staff OTP submission reached the loopback receiver "
             f"(prior={before}, total provider posts={deliveries})")


def totp_from_uri(uri, offset):
    secret = re.search(r"secret=([A-Z2-7=]+)", uri).group(1)
    key = base64.b32decode(secret + "=" * (-len(secret) % 8))
    counter = struct.pack(">Q", int(time.time()) // 30 + offset)
    digest = hmac.new(key, counter, hashlib.sha1).digest()
    position = digest[-1] & 0x0F
    value = struct.unpack(">I", digest[position:position + 4])[0] & 0x7FFFFFFF
    return f"{value % 1_000_000:06d}"


def app_environment(receiver_url):
    env = dict(
        PATH=os.environ["PATH"],
        DATABASE_URL=os.environ["DATABASE_URL"],
        TANKHOR_ENV="development",
        TANKHOR_ADAPTERS="real",
        TANKHOR_HTTP_BIND="127.0.0.1:0",
        TANKHOR_HTTP_MAX_BODY_BYTES="65536",
        TANKHOR_HTTP_MAX_INFLIGHT="32",
        TANKHOR_AUTH_ENCRYPTION_KEY="07" * 32,
        TANKHOR_AUTH_KEY_ID="fixture",
        TANKHOR_RP_ID="console.example.test",
        TANKHOR_AUTH_ORIGIN=ORIGIN,
        TANKHOR_KAVENEGAR_URL=receiver_url,
        TANKHOR_KAVENEGAR_KEY="synthetic",
        TANKHOR_KAVENEGAR_TEMPLATE="console",
        TANKHOR_SMS_IR_URL=receiver_url,
        TANKHOR_SMS_IR_KEY="synthetic",
        TANKHOR_SMS_IR_TEMPLATE="1",
        TANKHOR_SMS_IR_PARAMETER="console_code",
        TANKHOR_SMS_TIMEOUT_SECONDS="2",
        TANKHOR_OTP_MAX_ATTEMPTS="3",
        TANKHOR_OTP_INTAKE_CAPACITY="16",
    )
    env.update(json.loads(Path(__file__).with_name("identity-env.json").read_text()))
    # These journeys legitimately perform several sends/verifies per subject inside one
    # window; widen only the disposable fixture's rate limits (assertions unchanged).
    for key in ("SEND_PHONE_LIMIT", "SEND_NETWORK_LIMIT", "VERIFY_PHONE_LIMIT",
                "VERIFY_NETWORK_LIMIT"):
        env[f"TANKHOR_IDENTITY_{key}"] = "16"
    for name in ("OTP", "PRIMARY_PROOF", "CEREMONY", "ENROLLMENT", "SESSION_IDLE",
                 "SESSION_ABSOLUTE"):
        env[f"TANKHOR_{name}_TTL_SECONDS"] = "300"
    for name in ("SUBJECT_RATE", "ORIGIN_RATE"):
        env[f"TANKHOR_{name}_MAX_ATTEMPTS"] = "3"
        env[f"TANKHOR_{name}_WINDOW_SECONDS"] = "300"
    return env


def seed_admin(env):
    # The same guarded CLI precedent the real browser project uses before serving.
    system = [BIN, "seed-foundation", "--system-id",
              "019a53a0-0000-7000-8000-000000000099", "--operation-id",
              "019a53a0-0000-7000-8000-000000000098"]
    seeded = subprocess.run(system, env=env, capture_output=True, text=True)
    assert seeded.returncode == 0, f"seed-foundation failed: {seeded.stderr}"
    provision = [BIN, "provision-admin", "--operator-id",
                 "019a53a0-0000-7000-8000-000000000099", "--owner-authorized"]
    result = subprocess.run(provision, env={**env, "TANKHOR_BOOTSTRAP_PHONE": ADMIN_PHONE},
                            capture_output=True, text=True)
    assert result.returncode == 0, f"provision-admin failed: {result.stderr}"


def serve(env):
    app = subprocess.Popen(
        [BIN, "serve"], env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True
    )
    with selectors.DefaultSelector() as poll:
        poll.register(app.stdout, selectors.EVENT_READ)
        assert poll.select(15), "startup timed out"
    message = app.stdout.readline().strip()
    assert message.startswith("TANKHOR_LISTENING "), "app did not announce readiness"
    return app, message.split()[1]


def psql(query):
    result = subprocess.run(
        ["psql", os.environ["DATABASE_URL"], "-Atc", query],
        capture_output=True, text=True, check=True,
    )
    return result.stdout.strip()


def account_rows():
    return psql(
        "SELECT id, encode(phone_digest,'hex'), phone_version FROM identity_accounts ORDER BY id"
    ).splitlines()


def sign_in(jar, address, phone):
    status, _, page = request(jar, address, "/sign-in")
    assert status == 200, f"GET /sign-in returned {status}"
    status, sent_page = post(jar, address, "/sign-in/send",
                             fill(page, "/sign-in/send", {"phone": phone}))
    assert status == 200, f"send returned {status}"
    status, _, _ = request(jar, address, "/sign-in/verify",
                           fill(sent_page, "/sign-in/verify", {"code": code_for(phone)}))
    assert status == 303, f"verify returned {status}"


def journey_a(address):
    old, new = "09120006001", "09120006002"
    jar = Jar()
    sign_in(jar, address, old)
    assert request(jar, address, "/account")[0] == 200, "signed-in account read failed"
    before = account_rows()
    assert len(before) == 1, f"expected one account, got {before}"
    status, _, page = request(jar, address, "/account/phone")
    if status != 200:
        sys.exit(f"MISSING_ROUTE /account/phone returned {status}")
    status, old_sent = post(jar, address, "/account/phone/send-old",
                            fill(page, "/account/phone/send-old", {"phone": old}))
    assert status == 200, f"send-old returned {status}"
    code_old = code_for(old)
    status, new_sent = post(jar, address, "/account/phone/send-new",
                            fill(old_sent, "/account/phone/send-new", {"phone": new}))
    assert status == 200, f"send-new returned {status}"
    code_new = code_for(new)
    assert code_old != code_new, "both change codes must be distinct"
    status, wrong_page = post(
        jar, address, "/account/phone/confirm",
        fill(new_sent, "/account/phone/confirm", {"old_code": "000000", "new_code": code_new}))
    assert status == 422 and 'data-error="invalid-code"' in wrong_page, \
        f"wrong proof returned {status}"
    status, done = post(
        jar, address, "/account/phone/confirm",
        fill(wrong_page, "/account/phone/confirm",
             {"old_code": code_old, "new_code": code_new}))
    assert status == 200 and 'data-change="completed"' in done, f"confirm returned {status}"
    after = account_rows()
    assert len(after) == 1, f"change created/merged accounts: {after}"
    old_id, old_digest, old_version = before[0].split("|")
    new_id, new_digest, new_version = after[0].split("|")
    assert new_id == old_id, "account id changed"
    assert new_digest != old_digest, "phone digest did not move"
    assert int(new_version) == int(old_version) + 1, "phone_version must advance once"
    assert request(jar, address, "/account")[0] == 200, "same bearer lost after change"
    outsider = Jar()
    sign_in(outsider, address, old)
    assert len(account_rows()) == 2, "old number must no longer resolve the original account"


def staff_sign_in(jar, address):
    # The guarded browser project's HTTP-derivable precedent: purpose=addition enrolls
    # the second factor from the provisioning URI, then a normal re-login proves it.
    status, headers, page = request(jar, address, "/console/sign-in?lang=en&purpose=addition")
    assert status == 200, f"console purpose sign-in returned {status}"
    fields = forms(page)["/console/sign-in/request-code"]
    fields["phone"] = ADMIN_PHONE
    fields["purpose"] = "addition"
    fields["return"] = "/console/admins"
    seen = code_count(ADMIN_PHONE)
    status, headers, raw_page = request(jar, address, "/console/sign-in/request-code", fields)
    assert status == 303, f"console request-code returned {status}"
    status, _, otp_page = request(jar, address, dict(headers).get("location", ""))
    assert status == 200, f"console verify-code page returned {status}"
    status, enroll_page = post(
        jar, address, "/console/sign-in/verify-code",
        fill(otp_page, "/console/sign-in/verify-code", {"phone": ADMIN_PHONE,
                                                        "code": wait_for_code(ADMIN_PHONE, seen)}))
    assert status == 200, f"console verify-code returned {status}"
    status, begin_page = post(jar, address, "/console/enrol/totp/begin",
                              fill(enroll_page, "/console/enrol/totp/begin", {}))
    assert status == 200, f"enrol begin returned {status}"
    uri = re.search(r'id="provisioning"[^>]*>([^<]+)<', begin_page).group(1)
    status, _ = post(jar, address, "/console/enrol/totp/finish",
                     fill(begin_page, "/console/enrol/totp/finish",
                          {"code": totp_from_uri(uri, -1)}))
    assert status == 200, f"enrol finish returned {status}"
    jar.cookies = {}
    status, headers, page = request(jar, address, "/console/sign-in?lang=en")
    assert status == 200, f"console re-login sign-in returned {status}"
    seen = code_count(ADMIN_PHONE)
    status, otp_page = post(jar, address, "/console/sign-in/request-code",
                            fill(page, "/console/sign-in/request-code", {"phone": ADMIN_PHONE}))
    assert status == 200, f"second request-code returned {status}"
    status, factor_page = post(
        jar, address, "/console/sign-in/verify-code",
        fill(otp_page, "/console/sign-in/verify-code", {"phone": ADMIN_PHONE,
                                                        "code": wait_for_code(ADMIN_PHONE, seen)}))
    assert status == 200, f"second verify-code returned {status}"
    status, _ = post(jar, address, "/console/sign-in/totp",
                     fill(factor_page, "/console/sign-in/totp",
                          {"code": totp_from_uri(uri, 0)}))
    assert status == 200, f"console totp sign-in returned {status}"
    status, _, review_page = request(jar, address, "/console/support/phone-change/review")
    assert status == 200, f"operator review page returned {status}"
    return review_page


def journey_b(address):
    old, new = "09120006011", "09120006012"
    target = Jar()
    sign_in(target, address, old)
    before = account_rows()
    sessions_before = psql("SELECT count(*) FROM identity_sessions")
    claimant = Jar()
    status, _, page = request(claimant, address, "/account/phone/support")
    if status != 200:
        sys.exit(f"MISSING_ROUTE /account/phone/support returned {status}")
    assert "data-support-direction" in page
    request(claimant, address, "/sign-in")
    assert not claimant.bearer_seen(), "support direction must never issue a bearer"
    status, asked = post(
        claimant, address, "/account/phone/support/request",
        fill(page, "/account/phone/support/request", {"phone": old, "new_phone": new}))
    assert status == 200, f"support request returned {status}"
    assert not claimant.bearer_seen(), "support request must never issue a bearer"
    status, card = post(
        claimant, address, "/account/phone/support/verify",
        fill(asked, "/account/phone/support/verify", {"code": code_for(new)}))
    assert status == 200, f"support verify returned {status}"
    assert not claimant.bearer_seen(), "support verify must never issue a bearer"
    evidence = forms(card).get("/account/phone/support/complete", {})
    assert set(("case", "account", "version", "challenge", "sealed", "proof")) \
        <= set(evidence), f"case card hidden state incomplete: {sorted(evidence)}"
    staff = Jar()
    review_page = staff_sign_in(staff, address)
    status, approved = post(
        staff, address, "/console/support/phone-change/review",
        fill(review_page, "/console/support/phone-change/review", {
            "case": evidence["case"], "account": evidence["account"],
            "version": evidence["version"], "reason": "lost_number",
            "replacement": new, "proof": evidence["proof"],
            "challenge": evidence["challenge"]}))
    assert status == 200 and 'id="support-approval"' in approved, \
        f"staff approval returned {status}"
    assert not claimant.bearer_seen(), "staff approval must never issue the claimant a bearer"
    status, done = post(claimant, address, "/account/phone/support/complete",
                        fill(card, "/account/phone/support/complete", {}))
    assert status == 200 and 'data-change="completed"' in done, \
        f"assisted completion returned {status}"
    assert not claimant.bearer_seen(), "assisted path must never issue a bearer"
    after = account_rows()
    assert len(after) == len(before), "assisted rebind created or merged accounts"
    same = [row for row in after if row.split("|")[0] == before[0].split("|")[0]]
    assert len(same) == 1 and same[0] != before[0], "original account must move its number"
    assert psql("SELECT count(*) FROM identity_approvals WHERE consumed_at IS NOT NULL") == "1", \
        "approval consumed exactly once"
    assert psql("SELECT count(*) FROM identity_change_proofs WHERE consumed_at IS NOT NULL") == "1", \
        "proof consumed exactly once"
    assert psql("SELECT count(*) FROM identity_audit WHERE actor_id IS NOT NULL") == "1", \
        "exactly one attributed audit row"
    assert psql("SELECT count(*) FROM identity_sessions") == sessions_before, \
        "assisted path must not sign anyone in"


with ThreadingHTTPServer(("127.0.0.1", 0), Receiver) as receiver:
    worker = Thread(target=receiver.serve_forever)
    worker.start()
    url = f"http://127.0.0.1:{receiver.server_address[1]}"
    environment = app_environment(url)
    delivery_worker = None
    if JOURNEY == "B":
        seed_admin(environment)
        # Console OTPs reach providers only through the application worker;
        # the guarded browser launcher spawns the same two processes.
        delivery_worker = subprocess.Popen(
            [BIN, "worker"], env=environment,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    app, address = serve(environment)
    try:
        {"A": journey_a, "B": journey_b}[JOURNEY](address)
        print(f"JOURNEY_{JOURNEY}_OK")
    finally:
        app.terminate()
        app.wait()
        if delivery_worker is not None:
            delivery_worker.terminate()
            delivery_worker.wait()
        receiver.shutdown()
        worker.join()
