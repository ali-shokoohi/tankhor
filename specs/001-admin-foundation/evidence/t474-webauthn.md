# T474 — browser WebAuthn fixture scope and disposition

**Status: bridge verified; T474 blocked on browser enrollment entry.** The owner extended the original
harness-only scope to the debug fake passkey adapter, its focused contract and
regression tests, synthetic enrollment/seeding, necessary debug composition,
the Playwright fixtures/configuration and related isolated setup tests. Both
projects must use the delivered browser routes and standard signed WebAuthn.
Production verifier/policy changes, a new cross-layer dependency, public port
redesign, custom signature verification, and database migrations are outside
this authorization. The exception is specific to T474, not a TDD waiver.

The review traced the real options from `infra-auth/src/passkey.rs` (inside
`crates/`) through the begin services to the two Console templates. The pinned
webauthn-rs 0.6.2 protocol serializes both creation and request options inside
`publicKey`; the real contract's Python signer also reads that member. The
delivered `crates/web/static/passkey.js` reads a top-level `challenge`. It uses
`navigator.credentials.get` and serializes an assertion for both forms; it
does not call `create` or serialize an enrollment attestation. Correcting
only the fake adapter cannot fix the real project's sign-in page, even with
a pre-enrolled credential. Replacing this script from Playwright would test
a different client. This is a source finding, not a browser test result.

Baseline commands, with `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`:

- `cargo nextest run -p testkit --features fakes --test admin_authenticator_fake --status-level fail`: exit 0, 3 passed, 0 skipped (547e7e08-d8b1-4fd9-ac59-fb9ec4c4c638).
- `cargo nextest run -p infra-auth --test authenticator_contract --status-level fail`: exit 0, 2 passed, 0 skipped (debdf9dc-018e-4391-b5fd-90a2b42b72c5).

Neither baseline drives the delivered script.

## Additional owner decision: browser bridge

The owner authorized a test-first change to the delivered script, focused browser
tests and minimum necessary template changes. Neither owner decision changes the
original T474 task definition or its completion criteria.

From `e2e/`, with `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0` and
`PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers`:

```
unshare -Urn sh -c 'ip link set lo up && npx --no-install playwright test setup/bridge-browser.spec.ts'
```

- **RED** (unchanged bridge): exit 1, 2 failed. Both pages expected `submitted`;
  both received `Cannot read properties of undefined (reading 'replace')`.
  The request-options case independently enrolled its virtual authenticator with
  the real verifier before the assertion-page test. The native creation/request
  parsers and credential `toJSON()` were available in pinned Chromium.
- **GREEN** (same two tests): exit 0, 2 passed. The script selects `create` or
  `get` from the exact rendered finish action, passes nested `publicKey` to the
  corresponding native parser and serializes the returned browser credential.
  Chromium's `webauthn.create` attestation and `webauthn.get` signed assertion
  were accepted by the unchanged `infra_auth::passkey::PasskeyEngine`. Both
  tests checked local origin, challenge, CSRF preservation and zero observed
  CSP violations or off-origin requests.
- Expanded run: exit 0, 6 passed, including malformed JSON, missing challenge,
  cancellation and unsupported browser. The latter cases submitted no form
  and did not expose browser diagnostic text.

**Test boundary:** Playwright serves actual handler-rendered begin-page HTML
with the public-options element populated from a local real-verifier subprocess.
It loads the delivered JS and captures the finish form for verification through
private pipes. It does **not** run the application's finish HTTP handlers,
establish a Console session, or provide fake/real backend project acceptance.

Files in this bridge change: `crates/web/static/passkey.js`,
`crates/web/templates/console/{passkey,enrollment_passkey}.html`,
`crates/web/tests/passkey_browser_pages.rs`,
`crates/infra-auth/examples/browser_contract.rs` (test peer, no verifier change),
`e2e/setup/bridge-browser.spec.ts`, and this evidence file.

Post-change checks (same Cargo environment, all exit 0):

- `cargo nextest run --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --status-level fail`: 366 passed, 0 skipped; 54 binaries excluded by profile; run `84519bc7-8a7f-4744-8da1-ddf0eb7e1d4a`.
- `cargo nextest run --profile integration --status-level fail`: 71 passed, 0 skipped; 173 binaries excluded by profile; run `fbf0d102-7777-4baa-821a-0027e7c83dc4`.
- `cargo fmt --check`; `cargo clippy --all-targets --all-features -- -D warnings`;
  `cargo deny check`; `python3 scripts/check-architecture.py`;
  `python3 scripts/check-release-features.py`; `git diff --check`.

## Remaining scope decision: browser entry into authorized enrollment

The delivered phone form calls `handle_request_code` and `handle_verify_code`
in `crates/web/src/console/auth.rs`. Both supply only `AuthPurpose::SignIn`;
successful verification redirects to sign-in factor discovery. `eligible` in
`request_admin_otp.rs` distinguishes active sign-in from an authorized pending
enrollment. `handle_enrollment` in `crates/web/src/console/enrollment.rs`
requires an existing matching enrollment-purpose proof. Inviting or recovering
an administrator records authorization but does not issue that proof. This is
a route/source finding, not a failed browser-acceptance run.

A bridge or adapter fix cannot connect those operations. The separate debug
bootstrap fixture obtains its own proof internally and never hands one to the
browser. Request scope for a test-first OTP-to-enrollment handoff using existing
services and an independently validated browser-bound continuation. Do not
substitute a sign-in proof, inject proof cookies, or expose the internal fixture.
Browser-compatible fake verification and both full project setup checks remain
outstanding; T474 is unchecked and T475 has not started.

## Owner-authorized OTP handoff: HTTP RED, delivery decision pending

The owner authorized the request/verify HTTP handoff and, if necessary,
test-first service changes for purpose-correct proof issuance. The approval
requires generic responses, including protection against timing disclosure.

New tests in `crates/web/tests/auth_continuation.rs` exercise addition and
recovery independently. Each starts with a current protected authorization,
an issued browser cookie and CSRF token, and loopback connection metadata.
The recovery fixture uses epoch 1. No proof or session is installed by the test.

```
CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo nextest run -p web --features admin/mocks --test auth_continuation otp_handoff --no-fail-fast --status-level fail
```

RED, exit 100, run `b06191e9-4ef8-4aa6-a996-840a5f3be791`: 0 passed,
2 failed, 2 filtered out. Both requests produced the expected no-store 303,
then failed `authorized enrollment request must submit one OTP` (actual 0,
expected 1). Assertions after that point have not run successfully. No production
code changed and no GREEN is claimed for this handoff.

`RequestAdminOtp::execute` returns immediately after reservation for an ineligible
identity (lines 63–69). For an eligible identity it commits the challenge, waits
for the primary provider and any permitted fallback, and commits the submission
outcome before returning (lines 138–170). The HTTP handler awaits that result.
Thus exposing enrollment delivery on this path would put provider latency on
only one side of a generic acknowledgment. This is a source-level dependency,
not a measured timing attack. Moving the acknowledgment ahead of delivery changes
which persistence failures it can report. An owner decision is needed about
when a request is accepted and who owns pending delivery on failure or restart.
There is no change to delivery, authentication policy, schema, or task status.

### Owner decision: durable receipt before SMS submission

The owner subsequently authorized a bounded, pre-eligibility request intent on the existing OTP repository, **one** OTP delivery-state migration and a worker-owned delivery sequence. A receipt requires a confirmed durable commit. It does not attest to identity, authorization, provider submission, or delivery. The two original HTTP failures above remain the historical baseline.

The existing challenge table requires an administrator, security epoch and OTP digest. Those facts are not available at intake. Migration `0010_otp_delivery_work.sql` introduces a separate intent table without an administrator FK. The current implementation covers admission only: finite operator-supplied capacity (`TANKHOR_OTP_INTAKE_CAPACITY`), transactional insertion/rollback, exact pending-request coalescing and expiry. The recipient envelope authenticates the work ID, keyed identity, browser, purpose, predecessor and time bounds. The table does not contain a plaintext phone or OTP. There is no new port.

Intermediate TDD evidence (`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`):

| Boundary | Command / result |
|---|---|
| Mock and fake application intake | `cargo nextest run -p testkit --features fakes --test mock_request_admin_otp --test fake_request_admin_otp durable_intake --no-fail-fast --status-level fail`: exit 100, 0 passed, 2 failed, 3 filtered. Initial run `c9ec82e3-0c66-4bc7-9ff6-ace8dbae1dee`; strengthened storage expectations, same behavioral RED `44d00936-a3c3-4011-bfe4-b47dd9ac967d`. Mock observed forbidden administrator lookup; fake captured 1 primary SMS, expected 0. |
| Authenticated recipient context | `cargo nextest run -p testkit --features fakes --test admin_authenticator_fake queued_recipient --status-level fail`: missing typed context → 1 passed, 3 filtered (`9e38285f`). Real counterpart `cargo nextest run -p infra-auth --test authenticator_contract queued_recipient --status-level fail`: missing context encoding → 1 passed, 2 filtered (`cd455a7f`). Full `infra-auth`: 9 passed. |
| OTP admission shared contract | `cargo nextest run -p testkit --features fakes --test otp_challenge_repository_fake bounded_intake --status-level fail`: missing admission types/method → 1 passed, 2 filtered (`3b0647b1`). `cargo nextest run -p infra-postgres --profile integration --test integration_otp_challenge_repository --status-level fail`: missing real implementation → 1 passed, 0 skipped, restricted runtime role (`2ab1604f-ad03-4aef-bf39-1786629be689`). |
| Operator capacity | `cargo nextest run -p admin otp_intake_capacity_is_explicit_and_bounded --status-level fail`: missing required field/accessor → 1 passed, 61 filtered (`e7ed04bf`); full `admin` 62 passed. |
| SQLx after migration 0010 | `SQLX_OFFLINE=true just sqlx-prepare` and `SQLX_OFFLINE=true just sqlx-check`: exit 0, each using a fresh isolated database with ten migrations. Freshness uses `cargo sqlx prepare --check --workspace -- --all-targets --all-features`; locked offline workspace/all-target/all-feature check passed. This supplements the historical T470/T471 checks. |

### Enrollment handoff and executable recovery

The intake mock/fake drivers subsequently passed (2 passed, 3 filtered,
`e1d6dac5`): the receipt follows a committed protected intent and no provider
submission occurs in the request. The worker drivers failed on the missing
`process_one` method before implementation, then passed (3 passed, 2 filtered,
`4381dbaa`). The final issuance transaction consumes the intent, rechecks the
administrator, and writes the challenge digest and audit before calling SMS.
An audit-append failure in the PostgreSQL test left the intent available and
sent no SMS; retrying after recovery processed that same intent.

The original invitation/recovery HTTP RED is preserved above. With explicit
worker processing both tests still failed (0 passed, 2 failed, 2 filtered,
`efdea1de`): no SMS reached either authorized target. After exact-purpose OTP
and protected enrollment-page lookup were wired, **both passed** (`94d3a696`).
The enrollment redirect carries the public purpose, not a proof or session ID.
A precommit storage error returned 401 instead of the required retryable 503
(`715ab50e`); the corrected focused HTTP checks passed (`fcab8ee8`). Full web:
92 passed, 0 skipped (`a7a640c4`).

`cargo nextest run --profile integration -p app --features dev-fakes --test integration_worker real_worker_recovers_committed_otp_after_http_process_exit --status-level fail`:
exit 100, 0 passed, 1 failed, 1 filtered (`ab0478dc`), **“worker did not submit
the committed enrollment request”**. After wiring the application delivery
service in the real worker composition, the same test passed (1 passed, 1
filtered, `31c586f0`). It uses a fresh restricted-role PostgreSQL fixture,
obtains the generic HTTP receipt, kills the HTTP process, then starts a worker
and observes the expected approved-template request at a loopback SMS fixture.
This tests loss of the HTTP process *before* delivery, not loss of a worker
during an ambiguous provider operation. The isolated debug executable has a
supervised in-process worker over its own fake store (`2feac60a`); full app
dev-fakes suite: 9 passed (`07502fcf`).

Post-refactor checks, `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`:

- `cargo nextest run --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --no-fail-fast --status-level fail`: exit 0, 376 passed, 0 skipped; 54 profile-excluded binaries (`14d7664e`).
- `cargo nextest run --profile integration --features app/dev-fakes --no-fail-fast --status-level fail`: exit 0, 76 passed, 0 skipped; 174 profile-excluded binaries (`fa448062`).
- `python3 -m unittest discover -s scripts/tests`: exit 0, 25 passed.
- `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo deny check`, `python3 scripts/check-architecture.py`, `python3 scripts/check-release-features.py`, `git diff --check`: passed.

### Concurrent workers and an uncertain provider outcome

`cargo nextest run --profile integration -p app --features dev-fakes --test integration_worker --no-fail-fast --status-level fail`: exit 0, 3 passed, 0 skipped (`37ad98cc-43db-4e74-b901-90a9abd67672`). The added regression starts two real worker processes against the same restricted-role database. The synthetic provider holds the response to its first observed request. Both workers are killed, then a replacement runs for three seconds. The fixture observed one submission and no subsequent submission in that window. This case passed on its first run; there was no behavioral RED. It does not establish exactly-once delivery or that either provider accepted the SMS.

From `e2e/`, `PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers unshare -Urn sh -c 'ip link set lo up && npx --no-install playwright test setup/bridge-browser.spec.ts setup/axe-local.spec.ts'`: exit 0, 7 passed using the restored pinned Chromium Headless Shell. These are the delivered bridge and local axe setup checks, not backend project acceptance.

### Outstanding decision: retention of provider-attempt history

The current challenge records only the aggregate submission category. A separate record of primary/fallback attempts linked by challenge ID would be joinable to the target administrator, even if it contained no phone, code, or recipient envelope. Technical specification §10.1 requires logs to be retained anonymised per approved data policy; its 30-day rule applies to backups. The T474 delivery authorization requires explicit retention and cleanup but does not state when that association must be removed or how long anonymised attempt records should remain. The OTP validity deadline establishes when sending must stop, not a retention period for operational logs. No retention period has been selected or implemented here.

Outstanding: per-provider durable progress and terminal cleanup, browser-compatible fake WebAuthn and both backend project setup checks. T474 remains unchecked.

### Owner decision: attempt retention and post-restore safety

The owner subsequently set the live linkage cutoff to the **earlier** of final persisted disposition + 24 hours and challenge expiry + 72 hours. At the hard cutoff unresolved submissions must receive a terminal disposition, never a new send permit. Accepted means provider submission accepted, not handset delivery. Only non-identifying aggregate statistics may survive unlinking; their cutoff is 90 days after the UTC reporting day ends. These are new owner decisions. The independent 30-day backup policy does not extend live retention. Protected security audit and independent rate limits retain their own semantics.

First retention driver: `terminal_attempt_retention_contract` in `crates/testkit/src/contracts/otp_challenge_repository.rs`, registered in `crates/testkit/tests/otp_challenge_repository_fake.rs` and `crates/infra-postgres/tests/integration_otp_challenge_repository.rs`. Using explicit instants it checks an accepted result immediately before and at the 24-hour cutoff, including the outcome still joinable through the challenge, transaction rollback, repeat cleanup and preservation of the security challenge.

With `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`, both commands below exited **101** compiling the shared driver (`E0432`: no `ProviderSlot`; `E0599`: no `begin_attempt`, `finish_attempt` or `clean_delivery`). Zero tests executed. The PostgreSQL result is the same shared-interface RED, not independent SQL execution evidence.

```
cargo nextest run -p testkit --features fakes --test otp_challenge_repository_fake terminal_attempt_retention --status-level fail
cargo nextest run -p infra-postgres --profile integration --test integration_otp_challenge_repository --status-level fail
```

**Restore boundary, source finding:** A snapshot can contain a committed, still-unexpired request that was taken and submitted after that snapshot. Restoring it loses the later take, outcome and any in-database tombstone. A worker starting against that image sees the same eligible request as on an ordinary restart before delivery. `worker::run_from_env` validates the runtime role; neither that check nor `MIGRATOR.run` supplies knowledge of a restore. Running ordinary deadline cleanup cannot distinguish those histories. Purging all unexpired requests on every start would break the tested durable receipt. No live resend experiment was needed or run.

Decision requested: authorize a restore-only operator barrier that keeps public intake and senders stopped and invalidates **all** pre-restore delivery permits/intents (including potentially still-valid ones) before reopening, or specify a trusted source outside the restored database to distinguish surviving permits. There is no verified deployment gate in this checkpoint. No retention implementation, SQL change, aggregate anonymity claim, or T474 completion is recorded by this pair.

### Subsequent owner decision: deliberate restore reconciliation, not ordinary restart

The owner authorized invalidating restored delivery work, OTP challenges and temporary proofs, with public intake closed and old senders fenced. An ordinary restart must recover eligible committed work. The operator must not use the open marker as evidence that reconciliation succeeded.

With `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`:

| Test or gate | Actual result |
|---|---|
| Previous `terminal_attempt_retention_contract` interface RED → fake | Focused nextest: 1 passed, 3 filtered (`e1c56c4b`); full fake testkit: 190 passed (`da1a3e07`). |
| Same contract, PostgreSQL | Missing real trait implementation, exit 101; after adapter and migration `0011_otp_attempt_retention.sql`, `cargo test -p infra-postgres --test integration_otp_challenge_repository -- --nocapture` passed, 1 test. Two nextest setup refusals (105) executed zero tests; the successful run used the supported process-scoped fixture. |
| `cargo test -p app --features dev-fakes --test integration_worker same_pending_snapshot_is_delivered_on_restart_and_fenced_on_restore -- --nocapture` | Initial fixture connection, restore and process-shutdown errors excluded. Behavioral RED: `restored worker did not refuse closed-gate startup`, 0 passed, 1 failed, 3 filtered, exit 101. GREEN: 1 passed, 3 filtered, exit 0. The snapshot copy precedes submission. Normal restart submitted the pending request to the local provider; a newly launched worker on the restored copy refused startup with the external marker closed. |
| `cargo nextest run -p app --features dev-fakes --test fake_serve production_listener_requires_open_external_restore_gate --status-level fail` | RED: expected startup false, got true (`c930619b`, exit 100); GREEN: 1 passed, 5 filtered (`2f761e56`). The production listener requires an explicit absolute marker file with exactly `open` plus newline. |
| `cargo nextest run -p app --features dev-fakes --status-level fail` | 10 passed, 0 selected tests skipped, 5 binaries excluded (`22fc437d`), exit 0. |
| `SQLX_OFFLINE=true just sqlx-prepare`; `SQLX_OFFLINE=true just sqlx-check` | Both exit 0 against fresh databases with 11 migrations. Online metadata freshness and locked offline workspace/all-target/all-feature validation passed. |
| `cargo clippy --all-targets --all-features -- -D warnings` | Exit 0. |
| `cargo deny check` | **Exit 1**: advisory `RUSTSEC-2026-0592` applies to locked `url 2.5.8`; upstream fix `>=2.5.9`. Bans, licenses and sources passed. No exception added. |

Changes for these pairs: admin OTP repository port; testkit store, fake, shared contract and runner; infra-postgres OTP adapter, migration 0011, contract runner and generated SQLx metadata; app config, serve/worker startup, `fake_serve.rs`, `integration_worker.rs` and `tests/support/worker_receipt.py`.

**Operational limit — keep the gate closed on a known restore.** Startup refusal is tested, not fencing of a live sender. Block ingress, stop senders and deny old processes backend access outside the restored database before loading the snapshot. An already initiated external submission cannot be recalled. Atomic restore invalidation, temporary-proof checks, retention reconciliation, independent verification and controlled reopening have not been demonstrated. The paired test does not yet cover a fresh post-reconciliation request. No 90-day aggregate, physical erasure or exactly-once delivery claim.

**Separate reopening risk:** `VerifyConsoleAccess::execute` (`crates/admin/src/application/console_access.rs:38–56`) reads both the full session and the current administrator from the restored database. Restoring both sides of a later revocation can make their older epochs agree while the session is still within its time bounds. OTP-only invalidation cannot prove that this session or the restored administrator's permanent credential set is current. No stale full-session credential was exercised. Production reopening requires an independently trusted reconciliation of authority changes lost since the snapshot; permanent credentials, eligibility and immutable audit history were not changed by this step. T474 remains unchecked.

### Owner decision: independent restore authority; production stays closed

The owner requires an independently authenticated roster, retirement of all restored sessions, grants and factors, and fresh factor enrollment. Neither the snapshot nor its audit is independent approval. No deployed manifest, live-sender fence, invalidation, or controlled reopening was verified. The paired PostgreSQL regression covers ordinary restart and **new-process** closed-gate refusal only.

**Provisioning contract blocker.** `BootstrapAdmin::execute` refuses a nonempty administrator registry, even with owner authorization (`bootstrap_admin.rs:63–79`). Disabling every restored identity leaves that registry nonempty. `RecoverAdmin::execute` requires a different administrator's current, authorized full session (`recover_admin.rs:58–77`); none may be retained for this purpose. The existing `fake_bootstrap_admin` driver passed (1/1, `7b78a8e1`), preserving the bootstrap restriction. This is not a restored-session or restored-credential denial test. No new RED/GREEN for those denials is claimed. A distinct restore-only authorization to initiate **restricted enrollment** for an independently approved existing identity is needed. No privileged operation was added. An independent trust root, restore-instance binding and replay prevention must be specified before relying on such an approval.

### Locked dependency check — RUSTSEC-2026-0592

The working `Cargo.lock` already resolved `url 2.5.9`. `cargo tree --locked -i url@2.5.8 --workspace --all-features --depth 1` found no matching package (101); the same command for `2.5.9` passed. The existing diff against HEAD also includes `form_urlencoded 1.2.2 → 1.2.3` and one edge between already resolved `syn` versions. No update, waiver, or lockfile rewrite was made in this verification.

Cargo checks used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`:

| Check | Result |
|---|---|
| `cargo deny check`; `cargo check --locked --all-targets --all-features`; `cargo clippy --locked --all-targets --all-features -- -D warnings` | All exit 0. Advisory, bans, licenses and sources passed. |
| `cargo nextest run --locked --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --status-level fail` | Exit 0: 378 passed, 0 skipped; 54 binaries profile-excluded (`75c900ea`). |
| Focused locked `passkey`, `auth_continuation` and `fake_serve` suites, `-E 'test(/origin|ingress/)'` | Exit 0: 5 passed, 7 filtered (`87eb75b6`); includes real WebAuthn wrong-origin refusal, browser CSRF and trusted ingress. |
| Direct `rustc --test` probe linked to workspace `url` artifact identified by `url-2.5.9/src/` dep-info | Exit 0: 3 passed (HTTPS case/default port equivalence, distinct ports, distinct scheme/host). Offline upstream crate tests did not execute: missing `bencher` dev dependency (101). |
| `cargo nextest run --locked --profile integration --features app/dev-fakes --no-fail-fast --status-level fail` | **Setup failure, exit 105:** `fixture-runner: shared setup refused`; 0/78 run, 174 binaries profile-excluded (`3014ed01`). |
| Guarded `cargo test --locked -p app --features dev-fakes --test integration_worker same_pending_snapshot_is_delivered_on_restart_and_fenced_on_restore -- --nocapture`; `cargo test --locked -p infra-postgres --test integration_otp_challenge_repository -- --nocapture` | Exit 0: paired snapshot test 1 passed, 3 filtered; real repository contract 1 passed. These are not a successful full integration profile. |
| `cargo fmt --check`; `python3 scripts/check-architecture.py`; `python3 scripts/check-release-features.py` | All passed. |

No changes to production authentication, SQL, or migrations in this checkpoint. T474 is still the first incomplete task; neither old-factor denial nor T475 acceptance is established.

### Owner decision: first named administrator, enrollment only

The owner permits `RestoreAuthorizeEnrollment` to grant fresh enrollment eligibility to one independently approved existing identity while public intake and ordinary delivery remain closed. An approval must bind its issuer, target and independent identity check, scope, restore generation, database instance, approval ID and validity period. It is not authentication. Neither ordinary bootstrap nor another-admin recovery is extended.

Test-first checkpoint (all Cargo commands below used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`):

| Driver | Observation |
|---|---|
| `cargo nextest run --locked -p testkit --features fakes --test mock_restore_authorize_enrollment --test fake_restore_authorize_enrollment --status-level fail` | Exit 101. Both drivers require `admin::application::restore_authorize_enrollment`; unresolved import E0432. Zero tests executed. Mock expects no transaction on absent approval; fake expects the disabled target, credentials, sessions, pending proofs and audit to be unchanged. |
| `cargo nextest run --locked --profile integration -p infra-postgres --test integration_restore_authorize_enrollment --status-level fail` | Exit 101, same missing service. Zero tests executed; no PostgreSQL authorization behavior observed. |
| `cargo nextest run --locked -p app --test restore_approval --status-level fail` | Exit 100: 0 passed, 1 failed, 0 skipped (`392e21b1-b9a8-4379-b2ba-88db9dd98603`). Fixture generated and independently verified an Ed25519 signature for A, then invoked the executable for B without DB configuration. Assertion: `restore approval command is missing`. This demonstrates a missing CLI, **not** application-level signature verification or mismatch denial. |

Files added: `crates/testkit/tests/{mock,fake}_restore_authorize_enrollment.rs`, `crates/infra-postgres/tests/integration_restore_authorize_enrollment.rs`, `crates/app/tests/restore_approval.rs`, and `crates/app/tests/support/restore_approval.py`. No production service, CLI, SQL, migration or gate change in this step. The new drivers remain RED.

**Outstanding trust boundary.** A valid signature survives database rollback. A grant table or audit entry inside the restored database cannot prove that an approval was already presented. The external startup marker is an availability switch, not a generation, database identity or one-use approval ledger. A host-local receipt is insufficient if another operator host can execute the same manifest. Constitution III requires persistence behind repository ports; the current application-store contract uses one transactional store. The missing architectural input is where the independently controlled generation and one-use decision live, and who exclusively controls writes to that authority. One option for owner decision is a separately administered PostgreSQL recovery registry, inaccessible to normal app/worker roles and excluded from application restores, using a separate UoW instance. Reserve once externally before the grant transaction; on uncertain completion leave the approval spent and the gate closed pending independent reconciliation. Do not claim cross-store atomic commit.

**Maintenance completion boundary.** The ordinary `FinishPasskeyEnrollment` and `FinishTotpEnrollment` paths currently restore the target and insert a full session in the credential transaction. Suppressing the cookie alone would leave that session in storage. A restore-only grant must remain distinguishable through completion, without changing ordinary enrollment or turning an operator approval into management access. No runtime assertion about old credentials, a live fence, restricted enrollment or reopening is established here. The earlier full integration setup refusal (exit 105, 0/78 executed) remains separate and unresolved.

### Owner decision: independent Recovery Registry and maintenance session isolation

The registry is to use its own PostgreSQL instance, physical storage, operator role, credentials and backup lifecycle. Normal application and worker identities must have no write access. After the external gate, fencing, operator signature, generation, database, target, scope and time checks, a one-use reservation must **commit in the registry before** the application grant and its audit can commit. The two transactions are not atomic: after a confirmed reservation, a failed application grant leaves the approval spent; an unknown application commit requires inspection, not a retry. An uncertain registry commit cannot authorize an application write. These are required semantics, not implemented results.

- `python3 crates/app/tests/support/registry_storage_boundary.py` — exit 0. Two disposable PostgreSQL clusters had distinct system identifiers, data directories on different filesystems, and private Unix sockets. Restoring the application's saved table left the registry's committed marker set. Restoring the registry's own saved table to the pre-update state removed that marker from the database view. This used inert rows, with no operator authorization or grant: it verifies snapshot isolation, not signature verification, replay rejection or production administration.
- Added maintenance cases to `crates/testkit/tests/fake_finish_passkey_enrollment.rs` and `fake_finish_totp_enrollment.rs`. Each requires one fresh factor and audit event, no full session or management eligibility, rejection by the ordinary finish path, and refusal to reuse the ceremony. `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo nextest run --locked -p testkit --features fakes --test fake_finish_totp_enrollment --test fake_finish_passkey_enrollment maintenance_ --status-level fail` — exit 101, zero cases executed. The first compile also lacked a test helper; after removing that dependency, the missing interfaces were `domain::restore_grant`, `FakeState::restore_enrollment_grants`, and `finish_maintenance` on both finishers. No behavioral GREEN or cookie assertion is claimed. The earlier missing-service and unsupported-CLI results remain unchanged.

**Decision needed for requirement X:** a registry restored within the same generation can have the same rows, public key, system identity and still-valid signed approval as a registry in which the approval was never spent. The latest spend cannot be determined from those inputs. Name an independently retained, non-rollbackable record of the latest reservations, its custodian, and the fail-closed verification procedure for every operator host. Alternatively, a guaranteed *detected* registry restore could require external fencing and irrevocable retirement of the old generation before another reservation; that alone cannot establish detection of a silent rollback. No production gate, schema, operator role, or service was changed in this checkpoint. Live fencing, full reconciliation, maintenance isolation, application replay denial, backend browser fixtures and reopening remain unverified.
### Owner decision: immutable approval reservations — infrastructure prerequisite outstanding

The Security Owner / Recovery Operator controls the authoritative WORM journal outside **both** PostgreSQL restore domains. The Recovery Registry coordinates work; it does not decide that an approval is unspent. After closed-gate, fencing and signed approval checks, the coordinator must atomically create the canonical reservation keyed by the unique approval ID. The protected record binds the approval digest, restore generation, database instance, target, enrollment-only scope, operator, timestamp and immutable record identity. Only confirmed durable journal acceptance permits registry consumption; only confirmed registry commit permits the application grant and its atomic audit. Failure downstream leaves the reservation spent indefinitely. An uncertain write or a conflict requires independent reconciliation and leaves the gate closed.

**Provisioning check:** inspection of `deploy/compose.yml` found developer MinIO; review of workspace configuration literals and supplied environment-variable names found no designated recovery journal resource or coordinator configuration. No credential values were read and no external endpoint was contacted. This establishes a missing prerequisite in this environment, not that no service exists elsewhere.

To resume, the owner must designate an independently administered **test** resource and provision protected access for the coordinator and a fresh verifier. For S3, supply the non-secret account/bucket/region and role references through the operator configuration. Infrastructure verification needs versioning, Object Lock COMPLIANCE, enforced conditional first creation, denial of overwrite/deletion/delete markers, protected configuration and encryption keys, live version/retention inspection, exclusion of normal application/worker principals, and an indefinite spent-record preservation policy (a finite retain-until date alone is insufficient). Any equivalent service needs independently verifiable guarantees. Use synthetic records in an approved namespace suitable for permanent retention.

**Test X was not run.** The earlier two-cluster inert-marker result is not a journal reservation test. No WORM runtime RED/GREEN, maintenance session suppression, infrastructure fencing or safe reopening is claimed. No substitute backend was selected; the previous compile-only maintenance RED and integration setup refusal (exit 105, 0/78) still stand. T474 remains unchecked.

### Owner scope correction: ordinary browser setup and restore release readiness

Ordinary fake/real browser fixtures do not require a restore, a Recovery Registry, or a WORM journal. Production restore remains closed. Carry the following **blocking** requirements into T485/T486: an independently administered, verified immutable journal; one-use approval reservation and Test X across registry rollback; maintenance enrollment with zero full sessions; restored-session and restored-factor denial; live-worker infrastructure fencing; independent current administrator authority; controlled safe reopening; and complete restore integration evidence. Missing journal infrastructure means **BLOCKED**, never PASS. The readiness checker, its tests and workflow named by T485/T486 do not yet exist in this checkout. This entry tracks the requirements; it does not claim automated enforcement.

Workstream A checkpoint (`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0` for Cargo):

| Command | Actual result and coverage |
|---|---|
| `cargo nextest run --locked -p app --features dev-fakes --test fake_serve fake_console_serve_needs_no_database_minio_or_vendor --status-level fail` | Exit 0; 1 passed, 5 filtered; run `28ede1c1-c6a2-4fc4-a3a4-6926cf74c1fa`. Outbound-denied fake **executable HTTP** journey. |
| `cargo test --locked -p app --features dev-fakes --test integration_worker real_worker_recovers_committed_otp_after_http_process_exit -- --nocapture` | Exit 0; 1 passed, 3 filtered. Real PostgreSQL committed intake followed by independent worker submission to a synthetic provider. |
| From `e2e/`: `npx --no-install playwright test --list` | Exit 0; 7 tests in 2 files. The suite has a virtual-authenticator fixture and bridge tests; it does not yet have separately operational fake and PostgreSQL application projects. |
| From `e2e/`: `PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers unshare -Urn sh -c 'ip link set lo up && npx --no-install playwright test setup/bridge-browser.spec.ts setup/axe-local.spec.ts'` | Exit 0; 7 passed. Initial launch failed because the shell binary was absent. The official pinned `playwright install chromium --only-shell` download timed out on the first bounded attempt and succeeded on retry. These are local bridge/verifier and axe checks, not full authenticated browser journeys through both executables. |
| `cargo nextest run --locked --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --status-level fail` | Exit 101 during `cargo test --no-run`; **zero workspace tests executed**. The mock, fake and PostgreSQL restore-authorization drivers import the missing `admin::application::restore_authorize_enrollment` (E0432). The two fake enrollment completion drivers require `domain::restore_grant` (E0433), `FakeState::restore_enrollment_grants` (E0609), and `finish_maintenance` on both finishers (E0599). |

The last failure is the build dependency between the two workstreams: Cargo compiles the preserved restore drivers for the required workspace checkpoint even though ordinary browser authentication does not call restore code. No restore test was excluded, ignored, deleted or replaced to clear that gate. No claim of a full integration pass, backend browser setup completion or J5 acceptance. T474 remains the first incomplete task.

### Two executable Playwright projects: fixture checkpoint

`e2e/playwright.config.ts` now separates `setup`, `fake` and `real`. `e2e/run-backend.py` copies the selected locked debug binary to a private per-run directory and launches Playwright in a loopback-only network namespace. Both IPv4 and IPv6 off-host connection probes must fail before Playwright starts. For `real`, the guarded fixture runner owns the PostgreSQL service; the launcher creates a uniquely named database, migrates it with the migration role, and exposes only the fixture PostgreSQL endpoint via a private relay. Teardown drops that database. `e2e/backend.ts` starts and stops the children, uses a local TLS certificate pinned for the real browser project and captures synthetic provider submissions. `e2e/fixtures.ts` scopes the virtual authenticator to the browser test. `e2e/backend-smoke.spec.ts` uses the delivered forms and browser script. Runner artifacts are placed in the disposable directory, including on failure. No product code or restored-authority tests were changed in this checkpoint.

Commands used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0` for Cargo and the `/tmp/opencode/tankhor-pw-browsers` cache for Chromium revision 1255.

| Boundary | Observed result |
|---|---|
| `python3 e2e/run-backend.py fake` | Exit 0; 1 passed. `cargo build --locked -p app --bin app --features dev-fakes` succeeded. A browser requested and verified an OTP, submitted the controlled enrolled TOTP, and reached `/console/audit` with HTTP 200. No DB or vendor credentials. This does not exercise fake passkey verification. |
| `python3 e2e/run-backend.py real` | Exit 1; 1 failed. `cargo build --locked -p app --bin app` and `cargo build --locked -p testkit --bin fixture-runner` succeeded. Migrated PostgreSQL, restricted runtime, worker, localhost HTTPS, synthetic SMS and enrollment OTP worked. The delivered registration script posted to `/console/enrol/passkey/finish`: **expected 303, received 401**, repeated on the fresh-database rerun. Subsequent passkey sign-in and authenticated audit assertions were not reached. Database drop and temporary-directory cleanup completed on the failing run. |
| Isolated Chromium `setup` bridge and axe suite | 7 passed. Real verifier bridge evidence does not cover persistence and the actual finish handler. |
| Feature-enabled workspace CI and PostgreSQL integration nextest profiles | Both exited 101 during compilation, **zero tests executed**. The five unchanged restore targets still require `restore_authorize_enrollment`, `RestoreGrant`, the fake grant store, or `finish_maintenance`. This is separate from the earlier integration setup exit 105. |
| Repository checks | `cargo fmt --check`, `cargo deny check`, architecture and release-feature scripts and `git diff --check` passed. Full-feature all-target Clippy exited 101 compiling the unfinished targets. Python `unittest discover -s scripts/tests` ran 25 tests and reported 13 failures including subtests in nextest inventory/profile checks and testkit feature declarations. |

**Defects remain distinct.** The fake authenticator emits an opaque `public-options` fixture and compares the response to its internally issued `signed-fixture`; it does not produce browser creation options or verify a browser signature. The real executable accepts enrollment OTP and reaches the finish handler. A candidate explanation for the 401 is precision loss in the PostgreSQL round trip for timestamps used as ceremony authenticated data; the 401 alone does not establish the cause. No proof equality, verifier, CSRF or Origin check was relaxed. The release blockers above, including unavailable WORM/Test X, remain open. T474 is unchecked and T475 has not started.

### Real ceremony persistence diagnostic: reproduced and corrected

The controlled test captured the context actually supplied to the real authenticator by `BeginPasskeyEnrollment`. It read the committed pending record on a separate restricted PostgreSQL connection and reconstructed the finish context. With the original context the same protected bytes opened; with the reloaded context opening failed with `AuthenticationRequired`, before attestation verification. The exact-microsecond control opened with either context. The finish handler reports an uncached 401 without exposing this internal distinction.

| Controlled field (Unix nanoseconds) | Before sealing, original code | Independent read |
|---|---:|---:|
| Primary verification | 1767225600012345000 | 1767225600012345000 |
| Creation | 1767225600123456789 | 1767225600123456000 |
| Expiration | 1767225660123456789 | 1767225660123456000 |

SQLx encodes these `TIMESTAMPTZ` values in whole microseconds. The envelope authenticates all three timestamps in nanoseconds. Both registration and assertion now use whole-microsecond instants **before** constructing the state to be protected and persisted. Flooring the bounded deadline cannot extend it. Current-time authorization and final transactional checks still use the clock directly. The verifier, schema, HTTP contract and authenticated fields are unchanged; no second decoding path accepts previously inconsistent envelopes.

Test chronology (`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`):

- `env -u DATABASE_URL SQLX_OFFLINE=true cargo test --locked -p infra-postgres --test integration_passkey_enrollment_precision -- --test-threads=1`: **2 passed / 1 failed**, exit 101, then **3 passed**, exit 0. The negative controls refuse a changed browser binding, changing any single bound timestamp by 1 ns, and a modified envelope byte.
- Registration mock/fake begin drivers: **2 failed** before correction (`cea69603`); **2 passed** after it. The real browser then passed registration but got **401 at assertion finish** after clearing cookies and obtaining a fresh OTP. Assertion mock/fake precision drivers: **4 passed / 5 failed** before the corresponding fix. Intermediate fixture assertions compared the audit/session to a time 789 ns before issuance; corrected those expectations to the controlled clock time. Final four targets (`mock_begin_passkey_enrollment`, `fake_begin_passkey_enrollment`, `mock_passkey`, `fake_passkey`): **11 passed**, zero skipped (`bbe7fc83-221e-49e0-b9af-43a0fa16e89e`).
- `python3 e2e/run-backend.py real`: **1 passed**, exit 0. The delivered registration finish returned 303. With all cookies cleared and the virtual credential retained, a fresh OTP and signed browser assertion completed; `/console/audit` returned 200. `python3 e2e/run-backend.py fake`: **1 passed** on the OTP/TOTP branch. Isolated bridge/axe: **7 passed**. The fake TOTP result does not establish browser-compatible fake passkeys.
- `admin` and `infra-auth` suites: **71 passed**; guarded PostgreSQL single-use race and SessionStore contracts: **1 passed each**. Workspace CI and full integration profiles: **exit 101, zero tests executed**. The five unfinished restore targets remain unchanged; full-feature Clippy also exits 101 compiling them. `cargo fmt --check`, `cargo deny check`, architecture, release-feature and diff checks passed.
- `python3 -m unittest discover -s scripts/tests`: **25 tests; 13 reported failures** (including subtests), exit 1. Twelve are `cargo nextest list` inventory checks failing to compile the workspace: four profiles for each of two scenarios in `test_nextest_profiles_select_storage_tests_only`, plus four in `test_real_workspace_profiles_select_exact_fixture_binaries`. The thirteenth is the required-features manifest check for `fake_restore_authorize_enrollment`. These are separate from the observed real HTTP results.

Production changes: `crates/admin/src/application/{enrollment,passkey}.rs`. Test changes: `crates/infra-postgres/tests/{integration_passkey_enrollment_precision.rs,support/access.rs}` and `crates/testkit/tests/{mock_begin_passkey_enrollment,fake_begin_passkey_enrollment,mock_passkey,fake_passkey}.rs`. No migration or checked SQL changed. Production restore remains closed, Test X remains blocked, T474 remains unchecked.

### Debug fake registration: browser and adapter RED, dependency decision pending

The new `pending-passkey` loopback-only development fixture runs `SeedFoundation` and `BootstrapAdmin`, then stops before factor enrollment. Each browser test gets a separate fake executable and store. The browser uses the configured RP `console.example.test` and origin `https://console.example.test` through a loopback TLS proxy, local name mapping and a per-run certificate pin. The existing `enrolled-totp` fixture remains a separate case. Neither fixture uses a database or live vendor. The runner checks the private namespace and IPv4/IPv6 outbound denial; the three disposable run directories were absent after teardown.

Working directory: `/home/ali/Projects/self/tankhor`. Cargo and backend commands used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`.

1. `python3 e2e/run-backend.py fake`: initial setup run, exit 1 (1 passed, 1 failed). The old executable refused the new fixture selector before listening; this was not WebAuthn evidence.
2. Same command after fixture wiring, unchanged fake authenticator: exit 1 (1 passed, 1 failed). `isolated executable accepts a fresh browser authentication` passed the existing OTP/TOTP case. `pending fake administrator registers a browser passkey` passed fresh enrollment OTP verification, reached the authorized enrollment page, opened the begin form and clicked its finish button using the delivered script. Instrumented rerun: `Expected: 303`, `Received: "bridge failure: publicKey JSON=false, finish requests=0"`. No response payloads were logged. No registration was completed and no assertion test was run.
3. `cargo nextest run --locked -p testkit --features fakes --test admin_authenticator_fake enrollment_returns_browser_creation_options_for_the_configured_rp --status-level fail`: exit 100, 0 passed, 1 failed, 4 filtered, run `5ac6fe51-0de1-45e6-8b74-c595798e7274`. Assertion: `fake registration must issue WebAuthn creation-options JSON for its configured RP`. The fake emits an opaque synthetic option string; its finish implementation matches previously issued synthetic bytes. Producing JSON alone would not verify a browser signature.
4. `cargo tree --locked -p testkit --features fakes --edges normal --depth 1`: exit 0. Testkit has neither a direct WebAuthn library nor the serialization dependency used by the existing verifier. The reusable production `PasskeyEngine` is in `infra-auth`; the adapter boundary in `contracts/application-ports.md` §6 forbids testkit importing that crate. Decision requested: permit optional, fake-feature-only `testkit → webauthn-rs` (workspace-pinned 0.6.2) and `testkit → serde_json` for typed wire conversion. No manifest, lockfile, verifier or production auth policy was changed in this checkpoint.
5. `cargo fmt --check`, `python3 scripts/check-architecture.py`, `python3 scripts/check-release-features.py` and `git diff --check`: pass after formatting. Full fake/real contracts, real browser, assertion security regressions, bridge/axe, workspace CI, integration, Clippy, Python and cargo-deny were not rerun: the authorized dependency stop occurred before focused GREEN. Prior gate results above remain historical.

Files for this checkpoint: `crates/app/src/{serve.rs,composition/local_fixture.rs}`, `crates/testkit/tests/admin_authenticator_fake.rs`, `e2e/{backend.ts,fixtures.ts,playwright.config.ts,run-backend.py,fake-registration.spec.ts}`, and this report. All 491 IDs remain unique; T474 is the first incomplete task. Production restore remains closed and Test X blocked.

### Debug fake WebAuthn: registration and independent signed sign-in verified

The owner authorized two optional direct testkit dependencies, using the existing workspace declarations. The `fakes` feature still enables `contracts`; it now also enables `dep:webauthn-rs` and `dep:serde_json`. `cargo tree --locked -p testkit --no-default-features -e normal --depth 1` had neither direct edge. With `--features fakes`, both were present (`webauthn-rs 0.6.2`, `serde_json 1.0.154`). The only new lockfile entries for this change are those two names in testkit’s dependency list. No workspace pin or upstream feature changed.

The executable's debug composition selects the browser-capable fake. It keeps typed registration/assertion state in memory, bound to the original request and ceremony handle. Finish checks expiry and delegates verification to `webauthn-rs`; successful finish consumes the matching state under the mutex. The application stores the resulting public credential and applies its existing transaction and credential revision checks. The browser retains the private key. The browser path does not fall back to the synthetic proof matcher used by isolated service drivers.

**TDD sequence.** Commands below were run from `/home/ali/Projects/self/tankhor`, with `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0` for Rust builds and project runners.

1. Reused the prior begin-stage RED above. `cargo nextest run --locked -p testkit --features fakes --test admin_authenticator_fake enrollment_returns_browser_creation_options_for_the_configured_rp --status-level fail`: 1 passed, 4 filtered (`822c7db9`). `python3 e2e/run-backend.py fake` then reached the registration finish POST: expected 303, received **401**. Unlike the earlier failure, a real browser attestation was submitted.
2. `cargo nextest run --locked -p testkit --features fakes --test admin_authenticator_fake browser_registration --status-level fail`: valid registration refused, exit 100 (1 failed, 5 filtered, `dadaca5d`); after verifying the credential against its original registration state, exit 0 (1 passed, 5 filtered, `5d1d1787`). Wrong-origin and consumed-state cases rejected. The fake project then passed both the TOTP and registration cases.
3. Extended the passkey journey to clear **all** cookies, retain the virtual credential, and obtain a new sign-in OTP. Its first assertion begin returned **401**, expected 200; the independent TOTP case still passed. `cargo nextest run --locked -p testkit --features fakes --test admin_authenticator_fake browser_assertion --status-level fail`: `registered credential must start an assertion`, exit 100 (1 failed, 6 filtered, `28ede30f`). After adding assertion begin/finish using the selected stored credential and the library’s counter update, exit 0 (1 passed, 6 filtered, `e5622663`). Invalid signature, wrong origin, response for a different challenge, expired and already-consumed ceremonies rejected.
4. Final `python3 e2e/run-backend.py fake`: exit 0, **2 passed** in 4.2s. `isolated executable accepts a fresh browser authentication` covers OTP/TOTP. `pending fake administrator registers a browser passkey and signs in afresh` covers registration through the delivered finish handler, a new OTP and signed assertion after cookie clearing, assertion finish 303, and `/console/audit` returning 200 at the protected URL with the audit heading. Final `python3 e2e/run-backend.py real`: exit 0, **1 passed** in 3.8s through the separate PostgreSQL fixture. Both ran in the loopback-only namespace with IPv4/IPv6 outbound denial. Temporary run directories were cleaned; the real fixture completed teardown and its relays terminated.

| Other checks in this checkpoint | Observed result |
|---|---|
| `cargo nextest run --locked -p testkit --features fakes --test admin_authenticator_fake --test fake_passkey -p infra-auth --test authenticator_contract --test passkey --status-level fail` | Exit 0; 16 passed, 0 skipped (`59f77c7f`). Includes application no-session/rollback regression coverage and both authenticator contracts. |
| Isolated Chromium `playwright test --project=setup` in the loopback-only namespace | Exit 0; 7 passed (bridge and axe). |
| `cargo nextest run --locked --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --status-level fail`; `cargo nextest run --locked --profile integration --features app/dev-fakes --status-level fail` | Both exit 101 compiling preserved restore targets; zero tests executed. Missing interfaces include `restore_authorize_enrollment`, `RestoreGrant`, the fake grant store and `finish_maintenance`. |
| `cargo clippy --locked --all-targets --all-features -- -D warnings` | Exit 101. Corrected a needless pass-by-value and extracted the existing bind-address parser without changing its behavior. Final failure: unresolved restore service in `integration_restore_authorize_enrollment`. |
| `python3 -m unittest discover -s scripts/tests` | Exit 1; 25 tests, 13 reported failures including subtests (192.886s). Twelve nextest inventory checks across four profiles; one required-feature declaration check for the unfinished restore tests. |
| `cargo fmt --check`; `cargo deny check`; `python3 scripts/check-architecture.py`; `python3 scripts/check-release-features.py`; `git diff --check` | Exit 0. |

Changed in this checkpoint: `crates/testkit/Cargo.toml`, `Cargo.lock`, `crates/testkit/src/fakes/admin_authenticator.rs`, `crates/testkit/src/fakes/admin_authenticator/browser.rs`, `crates/testkit/tests/admin_authenticator_fake.rs`, `crates/testkit/tests/support/browser_passkey.rs`, `crates/app/src/{composition,serve}.rs`, `e2e/{backend.ts,fake-registration.spec.ts}`, and this report. No public port, production verifier, schema, delivered JS, CI profile, or restore target change. All 491 task IDs remain intact. Fake browser WebAuthn is verified; T474 is unchecked and T475 unstarted. Production restore remains CLOSED; Test X remains BLOCKED on the independent WORM resource.
### Restore test discovery: manifest correction and compile-only diagnosis

All commands in this checkpoint ran in `/home/ali/Projects/self/tankhor`. Before editing, `python3 -m unittest discover -s scripts/tests -p 'test_testkit_features.py' -v` ran one test and exited 1: `fake_restore_authorize_enrollment` lacked an explicit test target. Comparing **all 89** applicable file stems with the manifest found two omissions; the other 87 already required `fakes`. Added only `[[test]]` declarations for `fake_restore_authorize_enrollment` and `mock_restore_authorize_enrollment`, both with `required-features = ["fakes"]`, following the equivalent bootstrap drivers. The identical Python command then passed (1/1, exit 0). `cargo metadata --locked --no-deps --format-version 1` returned both source paths as targets of kind `test` requiring `fakes` (exit 0).

Fresh focused commands used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked --no-run` followed by the arguments in the table. Each exited **101 before execution**.

| Target arguments | Required observation | First compiler diagnostic and missing interface |
|---|---|---|
| `-p testkit --features fakes --test mock_restore_authorize_enrollment` | Absent approval returns an error and never begins an authorization transaction. | E0432 at line 2: missing `admin::application::restore_authorize_enrollment` exporting `RestoreAuthorizeEnrollment`. |
| `-p testkit --features fakes --test fake_restore_authorize_enrollment` | Disabled roster and audit remain unchanged; no pending proof, credential or session appears. | Same E0432 at line 3. |
| `-p infra-postgres --test integration_restore_authorize_enrollment` | Restricted PostgreSQL repository still returns the same disabled target and unchanged audit count after refusal. | Same E0432 at line 7; no database assertion executed. |
| `-p testkit --features fakes --test fake_finish_passkey_enrollment` | Ordinary finish refuses a maintenance grant. Maintenance finish commits a fresh credential and one audit event once, returns unit, and leaves no full session or active admin. | E0433 at line 192: missing `domain::restore_grant::RestoreGrant`; also E0609 for `FakeState::restore_enrollment_grants` and E0599 for `FinishPasskeyEnrollment::finish_maintenance`. |
| `-p testkit --features fakes --test fake_finish_totp_enrollment` | Same isolation and replay rules; the credential must retain the matched TOTP step. | E0433 at line 175: same missing grant type; also E0609 for the same fake field and E0599 for `FinishTotpEnrollment::finish_maintenance`. |

`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo nextest run --locked --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --status-level fail` exited 101, **zero tests executed**. Compiler output named both newly declared targets and the other three targets above. They remain selected for compilation. These are missing interfaces, not five observed runtime security failures.

**Proposed next owner decision:** authorize a separate application-service TDD step starting at `missing_restore_approval_never_opens_an_authorization_transaction`, paired with `restored_roster_without_independent_approval_stays_disabled` and the existing PostgreSQL driver. A missing input can be refused before journal access or `UnitOfWork::begin`; verifying that branch needs no WORM resource. The next implementation would belong in `crates/admin/src/application/restore_authorize_enrollment.rs` and its registration in `application/mod.rs`, with a real typed approval boundary. Do not add an always-deny service just to turn compile failures green. Those negative drivers cannot establish authority for any positive grant. That path requires independently verified, committed WORM reservation, followed by committed registry consumption before the application grant/audit transaction. Production infrastructure evidence remains unavailable.

Only `crates/testkit/Cargo.toml` and this report changed in this checkpoint. No implementation, test body, feature default, profile, migration, or gate was changed. The full Python suite, full integration profile, Clippy, browser and other repository suites were not rerun for this discovery-only checkpoint. The earlier 25-test/13-failure Python run and earlier Clippy/integration results remain historical; the focused Python pass does not supersede them. All 491 task IDs are unique, T474 remains first incomplete, and T475 is unstarted. Production restore remains CLOSED; Test X remains BLOCKED.
### Missing restore approval: stopped at the service input contract

Working directory: `/home/ali/Projects/self/tankhor`. Fresh baseline and confirmation: `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked -p testkit --features fakes --test mock_restore_authorize_enrollment --test fake_restore_authorize_enrollment` exited **101** both times. Both test binaries failed to compile: E0432, unresolved import `admin::application::restore_authorize_enrollment` (mock line 2, fake line 3). **Executed test names: none.** `missing_restore_approval_never_opens_an_authorization_transaction` did not observe a transaction count; `restored_roster_without_independent_approval_stays_disabled` did not observe a before/after state. This is interface RED only; no GREEN.

The required ordering is decided. The application input for `Some(...)` is not implemented: there is no coordinator-issued value establishing both a confirmed immutable reservation and confirmed registry consumption for this approval, generation, database and target. The `None` literals in all three drivers do not define the inner type of `Option`. `domain::admin_state::EnrollmentAuthorization` is state persisted on the target, not independent authority; `application::bootstrap_admin::OperatorContext` accepts a caller-provided authorization boolean for empty-registry bootstrap, not restore. A signed manifest alone would not establish consumption. Returning success on presence would confuse evidence of approval with a committed grant; returning an error for every input would be a placeholder. No service or module was added.

Smallest next decision: authorize a separate **precondition** contract and corresponding drivers, distinct from grant execution, whose successful output passes authenticated coordinator evidence onward for processing and never denotes a grant. Specify who can issue that evidence and how it is authenticated at the application boundary. If these drivers must remain tests of the complete `execute` entry point, defer that implementation until its real continuation can be implemented. A missing-input check itself needs no external resource; claiming a valid reservation and consumption does.

`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo check --locked -p admin -p testkit --features testkit/fakes,admin/mocks --lib`, `cargo fmt --check`, and `git diff --check`: exit 0. Library compilation does not exercise the restore tests. Guarded PostgreSQL test **not executed** because the pair did not pass; no database was used for these tests. No workspace checkpoint or full suite rerun or updated failure count. Only this evidence file changed in this checkpoint. T474 remains unchecked, T475 unstarted, production restore CLOSED, and Test X BLOCKED.
### Recovery Coordinator evidence: trust-contract review (no implementation)

The owner identifies the independent Recovery Coordinator as issuer, and defines the claim: the WORM reservation was confirmed first and the matching Recovery Registry consumption was confirmed second. The operator's original approval cannot attest to those subsequent actions. The Ed25519 key and `openssl pkeyutl` calls in `crates/app/tests/support/restore_approval.py:20–38` belong to a test of the original operator manifest. The manifest has neither a journal reservation nor a registry consumption reference. The fixture is not an approved verifier or trust root for a coordinator statement.

No approved coordinator wire/signature format, verifier, or provisioning contract for the coordinator public key and independently expected context was identified. **Proposal for owner approval, not an implemented contract:** the coordinator signs a versioned, domain-separated `TankhorRestoreConsumption/v1` statement with a dedicated Ed25519 key only after both confirmations. Specify RFC 8785 canonical UTF-8 JSON as the signed payload, with a fixed claim identifying the ordered confirmations, issuer and key ID, original approval ID and digest, target ID and identity binding, generation, database instance, enrollment-only scope, issue/expiry times, immutable journal reservation ID/version and confirmed registry consumption ID. The Security Owner provisions the pinned coordinator public key, authorized issuer and expected restore context through protected recovery configuration outside the request and both databases. Use an owner-approved operator-side Ed25519 verifier (proposed: OpenSSL `pkeyutl` on the exact canonical bytes); reject malformed or ambiguous encodings, untrusted keys, mismatches and expired evidence. A local verification result would authenticate this statement only, never create a grant or independently prove store commits or rollback resistance.

Fresh inspection (working directory `/home/ali/Projects/self/tankhor`):

```
rg -in --max-columns 220 'coordinator|post.consumption|TANKHOR_RESTORE_APPROVAL_KEY|ed25519' docs/*.md specs/001-admin-foundation/contracts crates deploy specs/001-admin-foundation/evidence/t474-webauthn.md | tail -38
sed -n '20,45p' crates/app/tests/support/restore_approval.py; tail -11 specs/001-admin-foundation/evidence/t474-webauthn.md
```

Both commands exited 0. The indexed symbol lookup for coordinator attestation/evidence/receipt names had zero matches; the conclusion also uses direct contract and fixture review. `git diff --check` exited 0. **Executed test names: none.** The contract prerequisite was not met, so there was no verifier implementation, ephemeral-key test, runtime RED/GREEN or fresh workspace checkpoint. The E0432 compile failures in the preceding entry are historical. Only this evidence report changed; all three existing service drivers remain registered and untouched. T474 remains unchecked, T475 unstarted, production restore CLOSED and Test X BLOCKED.

### Approved v1 coordinator statement: wire contract recorded; verifier dependency decision pending

The normative schema is now in [`contracts/application-ports.md` §7](../contracts/application-ports.md#7-operator-side-restore-evidence-tankhorrestoreconsumptionv1). It specifies the exact signed bytes, detached signature encoding, fixed ordered-confirmation claim, original approval digest input, independent context comparisons and half-open validity interval. The coordinator key is distinct from the approval key. The contract does not assert that a coordinator, trust anchor deployment, journal reservation or registry consumption exists.

Fresh prerequisite checks in `/home/ali/Projects/self/tankhor`:

- `rg -in 'rfc.?8785|serde_jcs|json-canonicaliz|canonicalize-json|\bjcs\b' --glob 'Cargo*' --glob '*requirements*' --glob '*pyproject*' --glob 'package*.json' --glob '!node_modules/**' --glob 'plan.md' .` — exit 1 (no matching declared implementation in the searched files).
- `python3 -I -c "import importlib.util; print({p:importlib.util.find_spec(p) is not None for p in ('rfc8785','jcs')})"` — exit 0, both absent. `python3 -m pip cache list 'rfc8785*'` — exit 1, system Python has no pip module; this is a tooling observation, not a verifier failure. `openssl version` — exit 0, OpenSSL 4.1.0.
- Read-only PyPI metadata for `https://pypi.org/pypi/rfc8785/0.1.4/json` identified `rfc8785==0.1.4`, Python ≥3.8, no non-extra runtime dependencies, wheel SHA-256 `520d690b448ecf0703691c76e1a34a24ddcd4fc5bc41d589cb7c58ec651bcd48`. This identifies a candidate dependency, not independent conformance evidence. No package was installed or vendored.
- `git diff --check` — exit 0. Task inventory check: 491 distinct IDs, first incomplete T474.

**Decision requested:** authorize this exact hash-pinned wheel without extras solely for the isolated Python recovery-operator verifier and its tests. No Rust, normal application, web, worker, or browser dependency edge. First check after approval: compare library output with independent RFC 8785 known-answer bytes before using it in a signature test. No custom canonicalizer or ordinary sorted JSON was substituted.

**Executed tests: none; no RED/GREEN claimed.** The dependency approval boundary was reached before verifier implementation. No local statement verification, ephemeral-key case, real coordinator, external store or application service ran. No workspace suite was rerun for these documentation-only changes. Only the feature contract and this evidence report changed this checkpoint. The three existing service drivers remain untouched and registered. T474 remains unchecked; T475 unstarted; production restore CLOSED; Test X BLOCKED on the independent WORM resource.

### Isolated v1 coordinator verifier: local checkpoint

Working directory: `/home/ali/Projects/self/tankhor`. Contract: `contracts/application-ports.md` §7. The operator-only requirements pin is `rfc8785==0.1.4`, wheel `rfc8785-0.1.4-py3-none-any.whl`, SHA-256 `520d690b448ecf0703691c76e1a34a24ddcd4fc5bc41d589cb7c58ec651bcd48`. No extras or transitive install. No application dependency or global installation.

Setup commands (exit 0; `V` resolved to `/tmp/opencode/t474-operator.aak6nNzh`):

```sh
V=$(mktemp -d /tmp/opencode/t474-operator.XXXXXXXX)
uv venv --python /usr/bin/python3 "$V/venv"
uv pip install --python "$V/venv/bin/python" --require-hashes --only-binary :all: --no-deps --index-url https://pypi.org/simple -r tools/recovery-operator/requirements.txt
```

All test commands used isolated Python and a private network namespace without external networking:

1. `unshare -Urn "$V/venv/bin/python" -IB -m unittest discover -s tools/recovery-operator -p test_canonical.py -v` — exit 0, **1 passed on first run**, before signature verification was implemented. `CanonicalDependencyTest.test_rfc8785_section_3_2_4_utf8_octets` compared §3.2.2's example input with independently transcribed [RFC 8785 §3.2.4](https://www.rfc-editor.org/rfc/rfc8785#section-3.2.4) expected UTF-8 octets. Dependency conformance only.
2. `unshare -Urn "$V/venv/bin/python" -IB -m unittest discover -s tools/recovery-operator -p test_consumption.py -k absent -v` — exit 1, loader `ModuleNotFoundError: No module named 'consumption'`. **Zero verifier test bodies executed**; interface RED, not an observed missing-evidence rejection.
3. `unshare -Urn "$V/venv/bin/python" -IB -m unittest discover -s tools/recovery-operator -v` — exit 0, **9 passed**, 0 skipped (0.449s). Executed the known-answer check above and these eight verifier tests:
   - `MissingEvidenceTest.test_absent_evidence_precedes_trust_tool_and_io`
   - `StatementTest.test_coordinator_signature_and_half_open_interval`
   - `StatementTest.test_exact_schema_and_encodings`
   - `StatementTest.test_missing_trust_and_verifier_tool_failure`
   - `StatementTest.test_operator_key_and_tampered_bytes_fail_signature`
   - `StatementTest.test_resigned_mismatches`
   - `StatementTest.test_signature_must_be_raw_64_bytes`
   - `StatementTest.test_signed_ambiguous_or_noncanonical_input`

OpenSSL verified the exact canonical bytes against the independently pinned ephemeral coordinator key. A genuine signature made by the operator key and an altered payload retaining the old signature both produced `InvalidSignature`; an unavailable executable (injected `FileNotFoundError`) produced `VerificationUnavailable`. Correctly signed wrong bindings and noncanonical bytes were refused. Both interval boundaries were exercised: issuance was accepted, expiration rejected. The missing-evidence test passed without the subprocess or temporary-file facilities. The verifier has no storage client, grant callback, or grant-bearing return value.

Files added: `tools/recovery-operator/{requirements.txt,consumption.py,test_canonical.py,test_consumption.py}`. Updated only this evidence file otherwise. `git diff --check` passed; task inventory remained 491 distinct IDs with T474 first incomplete. The unchanged Rust service drivers, workspace gates, and ordinary Python repository suite were not rerun for this isolated Python checkpoint. **No real coordinator, journal, registry or application authorization service ran.** Signature validity during the interval proves neither store commitment nor replay resistance. T474 remains unchecked, T475 unstarted, production restore CLOSED and Test X BLOCKED pending independent WORM infrastructure.
### Private restore apply: first executable transport boundary

The owner authorized an isolated mutually authenticated receiver and an application disposition keyed by approval ID. The three absent-approval drivers are unchanged. The new `app` integration driver uses a guarded, newly migrated disposable database and verifies `current_user = tankhor_fixture_runtime` before seeding the disabled synthetic target. It prepares separate ephemeral CA, receiver, client and statement-signing keys, independent expected bindings, a closed marker and the original JCS payload plus detached signature. It attempts two inherited socket pairs, not a listening endpoint. Its barrier, dropped post-commit acknowledgement and final inspection are **downstream assertions**, not observations from this run.

Working directory: `/home/ali/Projects/self/tankhor`. Commands and fresh results:

| Command | Result |
|---|---|
| `env -u DATABASE_URL TANKHOR_TEST_OPERATOR_PYTHON=/tmp/opencode/t474-operator.aak6nNzh/venv/bin/python CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked -p app --features dev-fakes --test integration_restore_apply duplicate_restore_consumption_commits_one_grant_and_one_audit_event -- --nocapture` | Exit 101; **1 test executed, 0 passed, 1 failed**. First failing assertion: `private restore-apply receiver missing before mTLS handshake`. The executable rejected `restore-apply-stdio`. No authenticated request reached an application transaction. The runner dropped the fixture DB before reporting the test failure. |
| `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked -p testkit --features fakes --test mock_restore_authorize_enrollment --test fake_restore_authorize_enrollment` | Exit 101, E0432 missing `admin::application::restore_authorize_enrollment`, **zero executed** (`missing_restore_approval_never_opens_an_authorization_transaction`, `restored_roster_without_independent_approval_stays_disabled`). |
| `env -u DATABASE_URL CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked -p infra-postgres --test integration_restore_authorize_enrollment -- --nocapture` | Exit 101, same E0432, **zero executed** (`restored_admin_without_approval_has_no_enrollment_grant`). |
| `cargo fmt --check`; `git diff --check` | Exit 0. |

**Fresh-connection counts: not measured** for dispositions, restricted grants, corresponding audit events, full sessions or activations. There was no post-commit acknowledgement to withhold. Wrong-peer, bad-statement, conflicting signed duplicate, pre-commit rollback and unknown-commit reconciliation behavior were not executed. No full workspace result is claimed. The accepted nine-test operator verifier remains local-only historical evidence.

**Receiver dependency decision requested before implementation:** permit narrowly scoped private-receiver use of `rustls = 0.23.46` (existing lock, client certificate validation plus exact pinned leaf identity), `ring = 0.17.14` (existing lock, dedicated pinned Ed25519 key) and `serde_json_canonicalizer = 0.4.1` (new Rust RFC 8785 dependency, contingent on known-answer and malformed-input checks). Reject duplicate members before canonicalization. The fixture's independent receiver configuration supplies the CA, exact coordinator peer pin, server keypair, separate coordinator signing pin, expected transaction context and trusted clock; asserted IDs cannot select keys or establish reconciliation. No production trust provisioning or normal public HTTP route. No dependency added, no new migration written, no receiver or positive grant implemented.

Changed for this checkpoint: `crates/app/Cargo.toml` (test registration only), `crates/app/tests/integration_restore_apply.rs`, `crates/app/tests/support/restore_apply_pair.py`, and this report. Current-history uniqueness and uncertain-commit handling are unverified; application rollback remains a separate reconciliation boundary. Test X is BLOCKED pending an independently administered WORM test resource. Production restore remains CLOSED. 491 distinct task IDs, first incomplete T474; T475 unstarted.
### Private Rust receiver: authenticated handoff reached; grant transaction blocked

The fixture-only `restore-apply-stdio` command (`unix`, `dev-fakes`) reads an inherited connected socket, requires a closed gate, validates the client certificate chain and pins the client leaf. The fixture client validates the receiver certificate and hostname. The receiver separately verifies a raw Ed25519 signature over the original RFC 8785 bytes, checks the strict §7 schema, validity and expected bindings from receiver configuration. The statement cannot select a key or endpoint. No listener, persistent database migration or grant writer was installed.

Lock delta relative to the worktree **at the start of this checkpoint**: app edges to the already locked `rustls 0.23.46`, `ring 0.17.14`, workspace `serde` (typed, duplicate-rejecting decoder), and `serde_json_canonicalizer 0.4.1`. Only two new packages: canonicalizer checksum `87f7bb64f8c7e9f783fdfe883b5fe93a90bee1597c63705baa91842c5f698620`, and `ryu-js 1.0.4` checksum `1f232fd0249f55adbe7f15bee58bbbd3d40708000b84e6482066d2ba599e08a9`. `cargo tree -p serde_json_canonicalizer@0.4.1 -e features` exited 0; dependencies are `ryu-js`, `serde` and `serde_json` (float_roundtrip). Rustls uses `std,ring` without its default features. No prior lockfile version was updated; no policy exception.

All commands used `/home/ali/Projects/self/tankhor`. Rust test commands below used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`.

- `cargo test --locked -p app --test restore_jcs`: exit 0, `canonicalizer_matches_rfc8785_section_3_2_4` **1 passed**, against independent published bytes before receiver implementation.
- `env -u DATABASE_URL TANKHOR_TEST_OPERATOR_PYTHON=/tmp/opencode/t474-operator.aak6nNzh/venv/bin/python cargo test --locked -p app --features dev-fakes --test integration_restore_apply duplicate_restore_consumption_commits_one_grant_and_one_audit_event -- --nocapture`: intermediate certificate fixture failures (including missing Authority Key Identifier) were setup errors. Corrected the ephemeral certificates; did not disable TLS validation. Final invocation: **1 executed, 0 passed, 1 failed**, exit 101. Same-CA wrong client → `restore peer refused`; pinned client with bad signature and pinned client with separately signed wrong generation → `restore statement refused`; pinned client and valid statement → `restore application reconciliation required`. These four probes ran without `DATABASE_URL`. Two synchronized authenticated requests then failed at **`verified handoff reached application boundary; no committed disposition`**, distinct from the earlier missing-command failure. Database teardown preceded the Rust test's final assertion.
- `cargo test --locked -p testkit --features fakes --test mock_restore_authorize_enrollment --test fake_restore_authorize_enrollment` and `env -u DATABASE_URL cargo test --locked -p infra-postgres --test integration_restore_authorize_enrollment -- --nocapture`: each exited 101, E0432 missing `admin::application::restore_authorize_enrollment`, **zero executed**. The three absent-approval drivers were preserved.
- `cargo fmt --check`, `cargo deny check` (advisories, bans, licenses and sources), `python3 scripts/check-architecture.py`, `python3 scripts/check-release-features.py`, `git diff --check`: exit 0. Workspace profiles were not rerun.

**Fresh-connection disposition / restricted grant / audit / full session / activation counts: not measured.** No application commit or postcommit acknowledgement occurred. Identical/conflicting duplicate handling, rollback on write failure and uncertain-commit inspection remain unverified. Current-history SQL uniqueness would not prove rollback resistance.

**Decision at the grant boundary:** authorize a distinct independently provisioned coordinator audit principal (never the target admin), a typed restore-enrollment grant action, and correlation from external approval ID to a separate application UUIDv7 audit event. `audit.rs` currently permits only `Actor::Admin`; `audit_repository.rs` persists `'admin'`. §7 approval IDs can be v4 while `AuditId` and `AdminId` require v7. Use a valid application target in the fixture and a Security Owner–reconciled mapping of `(database instance, generation, target, opaque identity binding)`; the restored phone lookup digest is not that mapping. The current fixture copies the binding to that digest. An audit count alone cannot establish truthful attribution. No positive grant was issued using those assumptions.

Files for this checkpoint: `Cargo.lock`, `crates/app/Cargo.toml`, `crates/app/src/{main,restore_receiver}.rs`, `crates/app/tests/restore_jcs.rs`, `crates/app/tests/support/restore_apply_pair.py`, and this report. Production restore CLOSED, Test X BLOCKED pending an independent WORM resource; T474 unchecked, T475 unstarted.
### Isolated restore apply: authenticated concurrent grant in current application history

The Security Owner's fixture reconciliation record supplies a UUIDv7 coordinator principal and a mapping of application database, generation, UUIDv7 administrator and opaque identity binding. That binding is distinct from the restored phone lookup digest. The private receiver checks the pinned TLS peer, the §7 signature and context, and the independent mapping before constructing the restricted application operation. Migration `0012_restore_enrollment_grant.sql` and the existing AdminRepository/UoW now put the approval disposition, target-specific restricted grant, and append-only audit event in one transaction. The actor is `RecoveryCoordinator`, the subject is the administrator, and the external approval UUID is linked to a separately generated UUIDv7 audit event. No full session or account activation is part of this transaction.

**Test sequence.** The earlier authenticated pair had failed at `verified handoff reached application boundary; no committed disposition`. The new shared admin repository contract initially could not compile without the restore claim/reservation methods, then passed on the fake. The real adapter initially lacked those methods (E0046, zero executed). The first grouped PostgreSQL audit run also exposed a test fixture that injected an audit failure by counting all earlier appends: `verify_rollback` got `prerequisite_unavailable` before the intended injection. Changed the fixture to arm the nontransactional failure sequence explicitly; the rollback assertion was retained.

Commands below ran in `/home/ali/Projects/self/tankhor`, with `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0` for Cargo builds. PostgreSQL tests used disposable guarded databases.

| Command | Observed result |
|---|---|
| `env -u DATABASE_URL TANKHOR_TEST_OPERATOR_PYTHON=/tmp/opencode/t474-operator.aak6nNzh/venv/bin/python cargo test --locked -p app --features dev-fakes --test integration_restore_apply duplicate_restore_consumption_commits_one_grant_and_one_audit_event -- --nocapture` | Exit 0; 1 executed, 1 passed (final run 2.77 s). Same-CA wrong peer refused at the peer boundary. Wrong signature and separately signed wrong context refused at the statement boundary. |
| `cargo test --locked -p testkit --features fakes --test mock_restore_authorize_enrollment --test fake_restore_authorize_enrollment --test admin_repository_fake --test audit_repository_fake` | Exit 0, 7 passed. Includes `missing_restore_approval_never_opens_an_authorization_transaction` and `restored_roster_without_independent_approval_stays_disabled`. |
| `env -u DATABASE_URL cargo test --locked -p infra-postgres --test integration_restore_authorize_enrollment --test integration_admin_repository --test integration_audit_repository -- --nocapture` | Exit 0, 6 passed (1 admin repository, 4 audit repository, 1 `restored_admin_without_approval_has_no_enrollment_grant`). |
| `cargo test --locked -p admin --lib -p web --features admin/mocks --test audit` | Exit 0, 61 passed: 55 admin, 2 web library, 4 audit HTTP. |

**Fresh restricted-role observations** (dispositions / grants / corresponding audit events / full sessions / active admins): four mismatched reconciliation cases and a deliberate failure before commit each left `0 / 0 / 0 / 0 / 0`. Two synchronized presentations, with one postcommit acknowledgement withheld, left `1 / 1 / 1 / 0 / 0`. A separately signed conflict was rejected; a later identical presentation recognized the existing disposition. The event and grant expiry stayed unchanged; the administrator remained deactivated at epoch 7. The acknowledgement test establishes recovery by inspection after a committed operation in this database. It did not induce a PostgreSQL driver-level unknown COMMIT outcome, exercise a real coordinator/WORM/registry, or roll back either restore domain.

**Workspace gates:** locked feature CI (`cargo nextest run --locked --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --status-level fail`) and integration (`cargo nextest run --locked --profile integration --features app/dev-fakes --no-fail-fast --status-level fail`) exited 101 before any test executed on the unimplemented maintenance enrollment interfaces. `SQLX_OFFLINE=true just sqlx-check` applied 12 migrations but failed during online workspace freshness compilation (exit 1); the recipe did not reach locked offline validation. `cargo clippy --locked --all-targets --all-features -- -D warnings` exited 101 on redundant closures in `integration_passkey_enrollment_precision.rs` (lines 163, 208, 231). `python3 -m unittest discover -s scripts/tests` exited 1: 25 tests, 12 reported nextest-inventory subtest failures (157.901 s). The manifest check passed. Formatting, dependency policy (all four categories), architecture, release-feature and diff checks passed.

Affected areas: kernel coordinator ID; admin restore application service, admin repository port and typed audit model; testkit admin/audit contracts and fake storage; PostgreSQL migration, admin/audit adapters and audit fixture; private app receiver and executable pair fixture; web audit filtering/rendering and its tests. No maintenance finish, public listener, production migration or reopening. All 491 task identities remain; T474 is unchecked and T475 unstarted. Production restore remains CLOSED. Test X is BLOCKED on the independent WORM resource.

### Maintenance finish: fresh target proof prerequisite

Working directory: `/home/ali/Projects/self/tankhor`. Cargo commands below used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`.

| Command | Observed result |
|---|---|
| `cargo test --locked -p testkit --features fakes --test fake_finish_passkey_enrollment --test fake_finish_totp_enrollment` | Exit 101 during compilation, zero tests executed. E0433 missing `domain::restore_grant`, E0609 missing `FakeState::restore_enrollment_grants`, E0599 missing both `finish_maintenance` methods. No finish, replay, transaction, or rollback assertion ran. |
| `cargo test --locked -p testkit --features fakes --test fake_request_admin_otp restore_grant_does_not_authorize_ordinary_enrollment_sms -- --exact` | Exit 0: 1 passed, 2 filtered. After the actual application grant operation with fixture authority, ordinary Addition and Recovery OTP requests were acknowledged and pumped, but neither produced an SMS, challenge, proof, credential or full session. The target stayed deactivated at epoch 7 with only the grant-issued audit. Passed on first execution; this verifies existing isolation. |
| `cargo test --locked -p testkit --features fakes --test fake_request_admin_otp` | Exit 0: 3 passed. |
| `env -u DATABASE_URL SQLX_OFFLINE=true cargo test --locked -p infra-postgres --test integration_passkey_enrollment_precision -- --test-threads=1` | Exit 0: 3 passed on the guarded fixture after the three method-reference substitutions. No assertions, inputs or precision coverage changed. |
| `cargo clippy --locked -p infra-postgres --test integration_passkey_enrollment_precision -- -D warnings`; `cargo fmt --check`; `git diff --check` | Exit 0. This is a targeted lint result, not full-feature workspace Clippy. |

**First blocker:** the grant in migration 0012 authorizes fresh enrollment for a specific deactivated target. The Security Owner's reconciled `identity_binding` in contract §7 is opaque and distinct from the restored phone lookup key. The private apply operation has no independently reconciled OTP destination. Ordinary `RequestAdminOtp::process_one` and `VerifyAdminOtp` require current ordinary enrollment eligibility; neither issues a grant-specific primary proof. The two maintenance test setups instead start with an invited administrator and an ordinary primary proof and add their synthetic grant *after* ceremony creation. That sequence cannot establish a fresh proof of the restored target's identity. Accepting it would let an ordinary pre-grant ceremony cross the restore boundary.

**Decision needed:** designate the trusted source of the current OTP destination and authorize its use by an isolated target-facing maintenance entry and separately controlled sender. Bind OTP issuance, verification, primary proof and factor ceremony to the exact committed grant, target, browser, current epoch and deadline. Keep the recipient protected, never return the OTP to the operator, and do not infer it from the restored phone digest. No second grant store was introduced.

Only `crates/testkit/tests/fake_request_admin_otp.rs`, `crates/infra-postgres/tests/integration_passkey_enrollment_precision.rs`, and this report changed in this checkpoint. Neither finisher was implemented. PostgreSQL maintenance completion, competing finishes, and completion rollback counts were **not measured**. The conditional SQLx online/locked-offline, workspace CI, integration, full Clippy, Python, dependency, architecture/release and browser gate sequence did not run: the initial finish gate did not pass. Earlier results, including the 12 Python inventory subtest failures, remain historical. All 491 task IDs remain intact; T474 unchecked, T475 unstarted. Production restore CLOSED; Test X BLOCKED.

### Maintenance OTP: recovery contact decision and implementation-scope stop

The owner specified an independently reconciled synthetic contact, a dedicated sender, and an isolated target-facing HTTPS flow. The contact is not the restored phone lookup digest or the coordinator statement's opaque identity binding. This resolves the previous destination question. The outstanding conflict is implementation scope: `tasks.md:970` limits T474 to E2E fixture setup and says “No app source or authentication bypass changes”; repository instructions require stopping on that conflict rather than rewriting the task during implementation.

Partial work preserved: `crates/admin/src/ports/admin_repository.rs` declares live grant lookup and consumption; `crates/testkit/src/fakes/{store,admin_repository}.rs` extends the existing disposition with issuance epoch and consumption state; `crates/testkit/src/contracts/admin_repository.rs` exercises the live-grant guards and one-use behavior. `e2e/maintenance.spec.ts` is a draft referencing an unimplemented `./maintenance-target` fixture; it has not run. No PostgreSQL counterpart, maintenance OTP issuance/verification, or factor completion was implemented in this checkpoint.

From `/home/ali/Projects/self/tankhor`, `cargo nextest run --locked -p testkit --features fakes --test admin_repository_fake --status-level fail` first failed at compilation with E0599 (missing `live_restore_grant` and `consume_restore_grant`; zero test bodies). After the fake implementation the shared contract passed. Confirmation: `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo nextest run --locked -p testkit --features fakes --test admin_repository_fake --status-level pass`: exit 0; `admin_repository_fake_passes_contract` **1 passed, 0 skipped**, run `bdbf2f6e-398f-4a2f-892d-f3a3e56dc112`. No maintenance delivery, browser proof, competing finish, rollback, or committed PostgreSQL counts were observed. The conditional SQLx, workspace CI, integration, lint, Python, browser and release gate sequence was not run. Task inventory: 491 rows, 491 unique IDs, first incomplete T474. Production restore remains CLOSED and Test X BLOCKED.

### Owner sign-off: T474 fixture setup

The owner accepts the original T474 deliverable: isolated fake and real Playwright projects, synthetic crypto/SMS fixtures, loopback services, outbound denial, virtual authenticators, and cleanup. The recorded `python3 e2e/run-backend.py fake` run passed both OTP/TOTP and passkey registration followed by fresh signed sign-in; the independent `python3 e2e/run-backend.py real` run passed the PostgreSQL passkey journey. Both runners checked IPv4/IPv6 outbound denial and completed teardown (lines 315, 345, 353 and 373–376 above).

Application source did change. The owner accepts the previously authorized real WebAuthn persistence repair and debug fake authenticator/composition changes as separate prerequisites (lines 329–349 and 365–387), not as fixture-only work or literal compliance with the no-app-source restriction. The task wording stands. No suites were rerun for sign-off. This closes fixture setup only: workspace CI, integration and SQLx gates remain unresolved, without waiver. Unfinished restore work remains open; production restore remains CLOSED and Test X remains BLOCKED on independent WORM infrastructure.
