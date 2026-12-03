"""Composition-only executable driver; all provider URLs are disposable loopback."""

from contextlib import contextmanager
from html.parser import HTMLParser
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import selectors
import subprocess
import sys
from threading import Thread
from urllib.parse import parse_qs, urlencode


class SignInForm(HTMLParser):
    def __init__(self, html):
        super().__init__()
        self.active = False
        self.fields = {}
        self.feed(html)

    def handle_starttag(self, tag, attributes):
        attrs = dict(attributes)
        if tag == "form":
            self.active = attrs.get("action") == "/sign-in/send"
        elif self.active and tag == "input" and attrs.get("type") == "hidden":
            self.fields[attrs["name"]] = attrs.get("value", "")

    def handle_endtag(self, tag):
        if tag == "form":
            self.active = False


@contextmanager
def server(env, *, reject=False):
    with subprocess.Popen([sys.argv[1], "serve"], env=env, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, text=True) as app:
        try:
            with selectors.DefaultSelector() as poll:
                poll.register(app.stdout, selectors.EVENT_READ)
                assert poll.select(15), "startup timed out"
            message = app.stdout.readline().strip()
            if reject:
                assert not message.startswith("TANKHOR_LISTENING "), "invalid identity config listened"
                assert app.wait(timeout=5) != 0, "invalid identity config was accepted"
                yield None
            else:
                assert message.startswith("TANKHOR_LISTENING "), "app did not announce readiness"
                yield message.split()[1]
        finally:
            app.terminate()
            try:
                app.wait(timeout=5)
            except subprocess.TimeoutExpired:
                app.kill()
                app.wait()


def request(address, path, *, fields=None, cookies=(), origin=None):
    conn = HTTPConnection(address, timeout=5)
    try:
        headers = {"Accept-Language": "en"}
        if fields is not None:
            headers.update({"Origin": origin, "Cookie": "; ".join(cookies),
                            "Content-Type": "application/x-www-form-urlencoded"})
        conn.request("GET" if fields is None else "POST", path,
                     None if fields is None else urlencode(fields), headers)
        reply = conn.getresponse()
        return reply.status, reply.getheaders(), reply.read().decode()
    finally:
        conn.close()


def check_routes(address):
    status, headers, page = request(address, "/sign-in")
    assert status == 200, f"user sign-in GET returned {status}"
    assert 'id="identity-signin"' in page
    assert request(address, "/account")[0] == 303
    assert request(address, "/console/sign-in")[0] == 200
    assert request(address, "/api/v1/identity/code")[0] == 404
    return SignInForm(page).fields, [value.split(";", 1)[0] for name, value in headers
                                   if name.lower() == "set-cookie"]


def real_config(env, provider):
    env.update(
        DATABASE_URL=os.environ["DATABASE_URL"], TANKHOR_AUTH_ENCRYPTION_KEY="07" * 32,
        TANKHOR_AUTH_KEY_ID="fixture", TANKHOR_RP_ID="console.example.test",
        TANKHOR_AUTH_ORIGIN="https://console.example.test", TANKHOR_KAVENEGAR_URL=provider,
        TANKHOR_KAVENEGAR_KEY="synthetic", TANKHOR_KAVENEGAR_TEMPLATE="console",
        TANKHOR_SMS_IR_URL=provider, TANKHOR_SMS_IR_KEY="synthetic", TANKHOR_SMS_IR_TEMPLATE="1",
        TANKHOR_SMS_IR_PARAMETER="console_code", TANKHOR_SMS_TIMEOUT_SECONDS="2",
        TANKHOR_OTP_MAX_ATTEMPTS="3", TANKHOR_OTP_INTAKE_CAPACITY="16",
    )
    env.update(json.loads(Path(__file__).with_name("identity-env.json").read_text()))
    for name in ("OTP", "PRIMARY_PROOF", "CEREMONY", "ENROLLMENT", "SESSION_IDLE", "SESSION_ABSOLUTE"):
        env[f"TANKHOR_{name}_TTL_SECONDS"] = "300"
    for name in ("SUBJECT_RATE", "ORIGIN_RATE"):
        env[f"TANKHOR_{name}_MAX_ATTEMPTS"] = "3"
        env[f"TANKHOR_{name}_WINDOW_SECONDS"] = "300"


def real(env):
    seen = []

    class Receiver(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            raw = self.rfile.read(int(self.headers["Content-Length"]))
            if self.path.endswith("/verify/lookup.json"):
                seen.append(("primary", parse_qs(raw.decode()).get("template")))
                self.send_response(503)
                payload = b"{}"
            elif self.path == "/v1/send/verify":
                body = json.loads(raw)
                seen.append(("secondary", body["templateId"], body["parameters"][0]["name"]))
                self.send_response(200)
                payload = b'{"status":1,"data":{"messageId":123}}'
            else:
                self.send_response(404)
                payload = b"{}"
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(payload)

    with ThreadingHTTPServer(("127.0.0.1", 0), Receiver) as receiver:
        worker = Thread(target=receiver.serve_forever)
        worker.start()
        try:
            real_config(env, f"http://127.0.0.1:{receiver.server_port}")
            with server(env) as address:
                fields, cookies = check_routes(address)
                status, _, _ = request(address, "/sign-in/send",
                                       fields={**fields, "phone": "09120000001"}, cookies=cookies,
                                       origin=env["TANKHOR_AUTH_ORIGIN"])
                assert status == 200, f"composed user submission returned {status}"
                assert seen == [("primary", ["user"]), ("secondary", 2, "user_code")]
            for overrides in (
                {"TANKHOR_IDENTITY_KEY": env["TANKHOR_AUTH_ENCRYPTION_KEY"]},
                {"TANKHOR_IDENTITY_KAVENEGAR_TEMPLATE": "console"},
                {"TANKHOR_IDENTITY_SMS_IR_TEMPLATE": "1"},
                {"TANKHOR_IDENTITY_OTP_TTL_SECONDS": "0"},
                {"TANKHOR_IDENTITY_SEND_PHONE_LIMIT": ""},
            ):
                with server({**env, **overrides}, reject=True):
                    pass
        finally:
            receiver.shutdown()
            worker.join()


mode = sys.argv[2]
environment = dict(PATH=os.environ["PATH"], TANKHOR_ENV="development", TANKHOR_ADAPTERS=mode,
                   TANKHOR_HTTP_BIND="127.0.0.1:0", TANKHOR_HTTP_MAX_BODY_BYTES="65536",
                   TANKHOR_HTTP_MAX_INFLIGHT="32")
if mode == "fake":
    with server(environment) as address:
        check_routes(address)
else:
    real(environment)
