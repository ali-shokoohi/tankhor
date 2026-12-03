---
name: tankhor-browser-fixtures
description: Set up and diagnose Tankhor's isolated Playwright projects, per-test PostgreSQL, synthetic SMS and signed WebAuthn journeys.
---

## When to use this

Use this for failures that depend on an executable, worker, browser credential, database lifetime or running two journeys in sequence. For rendered focus, contrast, preferences and CSP use [Console accessibility](../tankhor-console-a11y/SKILL.md). For release decisions use [quality and release](../tankhor-quality-release/SKILL.md). Ordinary browser fixtures do not authorize maintenance enrollment or production restore.

**Prerequisites.** Work from the repository root. Check the [toolchain](../../../docs/development.md) and [owned fixture contract](../../../specs/001-admin-foundation/contracts/integration-fixtures.md). Use locked Rust dependencies, Node/npm, Python 3, OpenSSL, Linux user/network namespaces and `ip`; for real, also Docker, PostgreSQL client tools and `socat`. Use no external `DATABASE_URL`, provider credentials, developer browser profile or proxy. Install pinned packages and the matching shell into the cache selected by the runner before entering the offline namespace. A failed build, missing shell, refused fixture or failed network probe is a setup blocker; report the first failed boundary and how many test bodies actually ran.

## From discovery to an authenticated journey

```sh
# Only when provisioning a browser test environment:
npm ci --prefix e2e
PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers node e2e/node_modules/playwright/cli.js install chromium --only-shell
# Discovery proves selection only. Setup checks the delivered bridge and local axe separately.
node e2e/node_modules/playwright/cli.js test -c e2e/playwright.config.ts --list
PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers unshare -Urn sh -c 'ip link set lo up && exec node e2e/node_modules/playwright/cli.js test -c e2e/playwright.config.ts --project=setup'
# Targeted acceptance (repeat with real); use the launcher, not Playwright directly.
env -u DATABASE_URL E2E_JOURNEY=J5_foundation_safe_change_and_recovery python3 e2e/run-backend.py fake
# Final projects: deliberately remove any focused selector.
env -u DATABASE_URL -u E2E_JOURNEY python3 e2e/run-backend.py fake
env -u DATABASE_URL -u E2E_JOURNEY python3 e2e/run-backend.py real
```

1. Inspect [`run-backend.py`](../../../e2e/run-backend.py). It builds and copies the selected binary to a private temporary directory; `unshare -Urn` brings up loopback alone. Both IPv4 and IPv6 off-host probes must fail **before** Chromium runs. Only the owned DB relay crosses that boundary. Keep pinned local TLS and RP/origin binding; do not substitute an unrestricted browser or disable certificate checking globally. The runner strips inherited environment, keeps failure output private and cleans up. Tracing, screenshots and video are off; never retain OTPs, cookies, key material or provisioning screens for diagnosis.
2. Inspect [`withConsole`](../../../e2e/backend.ts). **Fake:** fresh debug `dev-fakes` executable/in-memory store per test; `enrolled-totp` and `pending-passkey` are different starting states. No database, MinIO or live SMS. **Real:** outer fixture owner migrates a private template with the migration role; `freshRuntimeUrl` asks an argument-free local socket for a new clone for **each test**. Seed, provision, serve and worker use the restricted runtime identity; a loopback synthetic provider accepts the test submissions. Only the outer owner creates/drops databases. On success or failure terminate children and relays, drop clones then template, discard temp files. Never truncate or reseed a shared operator database.
3. Use the delivered forms. [`fixtures.ts`](../../../e2e/fixtures.ts) attaches a per-test CDP CTAP2 authenticator with resident key and user verification, then removes it and detaches. The delivered bridge consumes nested `publicKey`, uses `navigator.credentials.create` for registration, `get` for assertion, and posts the resulting credential with CSRF. On fresh sign-in, keep the authenticator but clear the cookies and obtain a new OTP. Both projects verify a **signed** assertion; fake does not mean unsigned JSON or a preinstalled session. See `pending fake administrator registers a browser passkey and signs in afresh` in [`fake-registration.spec.ts`](../../../e2e/fake-registration.spec.ts) and the real branch in [`backend-smoke.spec.ts`](../../../e2e/backend-smoke.spec.ts).
4. [`J5_foundation_safe_change_and_recovery`](../../../e2e/admin-foundation.spec.ts) runs once per backend. Assert draft/live separation, preview, approval, publish, history/audit and a *new reviewed rollback*; verify unknown impact stays unknown, all six flags are OFF, and the other admin's previously working cookie is refused after recovery. A bridge pass verifies credential transport; it does not exercise the finish handler, session persistence or J5.

## When the customer receives a code but staff do not

Compare the fixture's process list with [`withConsole`](../../../e2e/backend.ts). A loopback HTTP receiver with a running thread can receive customer submissions even when **no application worker** is draining Console intents. Use a bounded wait for a new matching submission; polling the last captured code can reuse a previous step. Record counts and readiness only. See [identity lifecycle diagnosis](../tankhor-identity-lifecycle/SKILL.md) for the worked example and separate proof, approval and rebind checks.

## Worked diagnosis: first real test passes, second fails before sign-in

**Symptom.** A two-test run passed the preference handoff, then `provision-admin` failed in backend smoke. Filtered runs on their own had passed. **Diagnosis.** Locate the last completed step: `withConsole` failed before the second browser journey. The database already contained the first administrator; a new page or a new app process does not reset PostgreSQL. **Repair.** Allocate a fresh clone from the migrated template before *each* seed/provision/worker/serve cycle. Keep migration and cleanup authority outside the browser; do not weaken the empty-registry bootstrap rule. **Result.** The same two-case selection went from 1/2 to 2/2; the [final unfiltered results](../../../specs/001-admin-foundation/evidence/phase9-final-groups.md#t491--final-foundation-acceptance) were real 6/6, fake 12/12, and separate setup 7/7. These are recorded runs, not results for a new checkout.

**Different symptom: delivered enrollment finish returns 401 on real only.** Compare the protected context *before sealing* to an independent read of the committed ceremony, without printing secrets. PostgreSQL stored microseconds while the envelope authenticated nanoseconds. `c_submicrosecond_enrollment_round_trips` in [`integration_passkey_enrollment_precision.rs`](../../../crates/infra-postgres/tests/integration_passkey_enrollment_precision.rs) distinguished this from a verifier error. Normalize the registration **and assertion** timestamps before protection and persistence, preserving current-time rechecks and never extending expiry. The three precision cases passed; a fresh signed real sign-in reached protected audit. See the [separate diagnoses and T474 sign-off](../../../specs/001-admin-foundation/evidence/t474-webauthn.md#owner-sign-off-t474-fixture-setup) and [J5 results](../../../specs/001-admin-foundation/evidence/t475-j5.md#t475-completion--reviewed-rollback-and-another-admin-recovery). Neither virtual user presence nor a loopback provider is physical-device, live-delivery or restore evidence.
