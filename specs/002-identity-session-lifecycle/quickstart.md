# Validate Feature 002: end-user identity, sessions and account lifecycle

**Start with the evidence boundary.** Today the [workspace](../../Cargo.toml) and guarded browser projects can exercise Foundation, including both SMS transports. An admin OTP or a green Console journey is not an end-user sign-in. The 002 acceptance cases below become runnable when the identity crate, routes, runners and journeys are delivered. No results are claimed by this planning guide. Run commands from the repository root.

Use the [002 spec](spec.md) for outcomes, the [Plan common block and 002 brief](../../docs/tankhor-rust-implementation-pack.md) for engineering constraints, and the [Foundation knowledge index](../001-admin-foundation/knowledge/README.md) for fixture diagnostics. The [historical gate table](../001-admin-foundation/evidence/phase9-final-groups.md#t491--final-foundation-acceptance) is a regression reference, not a target count for 002.

## 1. Prepare a disposable workstation

Follow the version checks in [development.md](../../docs/development.md#pinned-versions): Rust 1.98.1 with rustfmt, clippy and llvm-tools-preview; nextest **0.9.151**, sqlx-cli 0.9.0, cargo-deny 0.20.2, cargo-llvm-cov 0.9.1, cargo-mutants 27.1.0, just 1.59.0, Python 3, Node 26.11.1/npm 11.20.0, Docker Engine 29.x/Compose v5.x. Linux needs working user/network namespaces, `ip`, OpenSSL, `socat`, and PostgreSQL client tools (`psql`, `createdb`, `dropdb`). Provision the lockfile dependencies, pinned images, Chromium shell and system libraries before entering the offline browser namespace. For the full integration profile, provision the private, hash-pinned operator interpreter and export `TANKHOR_TEST_OPERATOR_PYTHON` as in [001 prerequisites](../001-admin-foundation/quickstart.md#1-prerequisites); it is for a synthetic regression fixture, not production recovery.

```sh
# In a clean validation shell; no inherited application DB, SMS secrets or proxy.
unset DATABASE_URL TANKHOR_MIGRATION_DATABASE_URL E2E_JOURNEY
export SQLX_OFFLINE=true
just test-tools
npm ci --prefix e2e
PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers \
  node e2e/node_modules/playwright/cli.js install chromium --only-shell
```

Use synthetic numbers and disposable credentials, private temporary directories and shell tracing off. Never place secrets in argv, print environment dumps, or retain OTPs, cookies, submitted forms or phone numbers as evidence. Use one application-wide adapter mode: debug `dev-fakes` on loopback needs no DB, MinIO or vendor; real validation uses restricted local Postgres and controlled provider endpoints. Do not point runners at developer Compose, staging, production or live SMS.

## 2. Drive the port and service before the implementation

These **existing Foundation examples** establish executable runner shapes:

```sh
cargo nextest run --locked -p testkit --features fakes --test unit_of_work_fake
cargo nextest run --locked -p testkit --features fakes --test mock_request_admin_otp --test fake_request_admin_otp
cargo nextest run --locked -p testkit --features fakes --test sms_sender_fake
cargo nextest run --locked -p infra-sms --test kavenegar --test sms_ir
cargo nextest run --locked --profile integration -p infra-postgres --test integration_unit_of_work
```

For each new or changed 002 port, run a shared `testkit` contract against its transaction-aware fake **before writing the real adapter**. Drive every real implementation with the same assertions: both Kavenegar and SMS.ir for SMS, the restricted Postgres adapter for persistence. Keep SQL inspection inside `infra-postgres` or permitted `testkit` helpers, not `app`. The [current sender contract](../../crates/testkit/src/contracts/sms_sender.rs) exercises an **admin** template, typed submission outcomes, payload fidelity and redaction. It does not establish that a service chose to fail over or that the user could verify the delivered code.

For each 002 application service, observe **two REDs before its implementation**: (1) direct `mockall` interactions with positive argument/count expectations, order where material, and calls forbidden on refusal; (2) behavior against one shared `FakeStore`, controlled clock and IDs, inspecting committed state, rollback and retry. For example, successful verification consumes one challenge and creates/reuses one account plus one fresh session atomically; a refused/rolled-back verification cannot leave a partial account or grant. Prove stable operation keys on replay and explicit conflicts on competing writes. HTTP RED cannot substitute for either service RED. Run minimum GREEN on the same selection, then the affected crate suite.

Once registered, use `cargo nextest list --locked -p testkit --features fakes` to find the actual 002 target names; pass each to `cargo nextest run --locked -p testkit --features fakes --test "$target"` with `target` set to the registered name. Run `cargo nextest run --locked -p identity --all-features` **only once `identity` exists**. Include its mock feature in the feature-selected CI inventory when delivered. Record revision, FR/AC, exact command, mode/features, first relevant assertion or compiler diagnostic, exit status and selected/executed/skipped counts. Distinguish intended compile-only RED (zero bodies), setup refusal, missing selection and a behavioral failure. A passing setup or existing behavior is “passed on first execution.”

## 3. Prove schema, permissions and commits separately

Use the [owned fixture contract](../001-admin-foundation/contracts/integration-fixtures.md) and the [actual recipes](../../justfile). The bootstrap profile tests the helper without recursively invoking shared setup. Integration setup owns one labelled PostgreSQL 16 service per run; `#[sqlx::test]` and the canonical `infra_postgres::MIGRATOR` give each case a separate migrated DB. Check owner/run labels, loopback binding, protected credentials, authenticated role readiness and live-run lease. Refuse foreign URLs or an active competing run. For a Cargo/IDE fallback use the prepared repository launcher; only its scoped child receives the fixture endpoint. No MinIO is required for identity.

```sh
cargo nextest run --locked --profile fixture-bootstrap -p testkit
# With an additive migration / changed checked query, before declaring GREEN:
just sqlx-prepare
git status --short -- .sqlx
git diff -- .sqlx
just sqlx-check
SQLX_OFFLINE=true cargo check --locked --workspace --all-targets --all-features
SQLX_OFFLINE=true cargo build --locked --workspace --all-targets --all-features
cargo nextest run --locked --profile integration -p infra-postgres
```

`just sqlx-prepare` allocates a disposable database, migrates as `tankhor_fixture_migration`, then runs online `cargo sqlx prepare --workspace -- --all-targets --all-features` as `tankhor_fixture_preparation`. Review new metadata files as well as the diff. `just sqlx-check` repeats on a fresh migrated DB with online `prepare --check`, **then** performs the locked offline all-target/all-feature check. If online fails, that recipe's offline leg did not run. An offline build alone cannot detect drift against the new schema. Never hand-edit cached metadata to pass.

Run the delivered identity integration cases with the **non-owner runtime role**, not fixture-admin, migration or preparation privileges. Assert approved reads/writes work; DDL, privilege escalation and forbidden audit mutations are refused. From an independent restricted connection observe committed postconditions: concurrent first verifies cannot duplicate accounts or accept a code twice; competing confirmation, restoration and sweep cannot commit contradictory states; retries do not duplicate a session transition, audit or outcome. Force a failure between related writes and verify that none persist. Include denied old-cookie reads after a successful restore. Close pools before cleanup. Use `just test-down` only after the owned local lease is inactive and all consumers are done; CI teardown must match its exact run. Do not prune Docker or drop an unrelated database.

## 4. Exercise the delivered HTML in isolated browsers

```sh
# Discovery only: check that every identity title appears under BOTH projects once added.
node e2e/node_modules/playwright/cli.js test -c e2e/playwright.config.ts --list
PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers unshare -Urn sh -c \
  'ip link set lo up && exec node e2e/node_modules/playwright/cli.js test -c e2e/playwright.config.ts --project=setup'
# Executed, unfiltered projects; repeat after targeted diagnosis.
env -u DATABASE_URL -u E2E_JOURNEY python3 e2e/run-backend.py fake
env -u DATABASE_URL -u E2E_JOURNEY python3 e2e/run-backend.py real
```

The [launcher](../../e2e/run-backend.py) starts a copied executable with a private HOME, loopback-only namespace and failed off-host IPv4 **and** IPv6 probes before Chromium. Keep ephemeral pinned TLS and strict CSP. Fake needs a fresh in-memory app per test. Real migrates a private template, allocates a fresh clone **per test**, and permits only the owned database relay. Seed/serve/worker use restricted runtime credentials; only the outer owner creates/drops clones. Within one two-device scenario use independent browser contexts A/B against the **same** test app/database; across scenarios share neither DB nor cookies. Discard temporary keys, submissions, children, relays and clones on failure too. Leave trace, screenshots and video off.

The [project match lists](../../e2e/playwright.config.ts) and focused selector allowlist currently cover Foundation. A made-up `E2E_JOURNEY` can be ignored and execute the baseline. Inspect executed **titles and counts**; setup, discovery, an empty selection or an admin journey is not 002 acceptance. The existing [real Console fixture](../../e2e/backend.ts) accepts the primary provider's form only, even though both provider URLs are configured. Admin provisioning, fake admin codes, passkeys and enrollment are not end-user proofs.

**002 SMS acceptance:** use an isolated end-user fixture, not a shared operator browser. In fake mode use the code actually captured by the synthetic sender. In real mode exercise both real adapters against controlled loopback receivers, with separate expectations: (a) Kavenegar accepts its form; SMS.ir receives nothing; (b) Kavenegar returns 5xx, then SMS.ir accepts the verification JSON/template/parameter; exactly one user request, no manual resend; (c) both fail, no sign-in, bounded retry/countdown and cancellable origin. For each successful route, type the six digits received by that receiver into the real form, submit, and open protected account access. Acceptance of a wire request alone is insufficient. Failover belongs to the application, not one adapter calling the other. Keep only provider category, counts and outcome; never copy message contents to the report.

### 002 acceptance record — what each driver must observe

| Requirement | Driver and observable result after delivery |
|---|---|
| FR-IDN-01–04 / AC-IDN-6 / SC-03 | Proptest canonical phone round-trips; cross national/international prefixes with Persian/Latin digits. All four resolve to one subject for account lookup and limits. With a controlled clock distinguish invalid number, wrong/used/expired code, cooldown, exhausted attempts and retry-after. Exercise send **and** verify limits per number across spellings and per trusted network origin across numbers, including boundary instants. No account/session on request, wrong proof, expiry or cancel. First successful verification creates exactly one account; returning verification reuses it. |
| FR-IDN-05/06 / AC-IDN-1/2 / SC-01/02 | HTTP `oneshot` and rendered full-page/htmx: success and cancel for try-on (including free; exact style/garment/target), ring model (highlight/preselection), sample (styles/images), Create Project (empty selection), Set aside, save photo and Saved. Compare typed action, previous location and exact selection; reject changed, expired or replayed origin state. Carry signed, short-lived server-side state rather than choices or credentials in the URL. Cancel has no side effects; successful handoff neither generates, debits nor waives permanent-save consent. Actual saves and module screens require their owners below. |
| FR-IDN-07/08 / AC-IDN-3 / SC-04 | A signs in; B independently verifies the same number without expelling A. Check one user identity across delivered end-user route guards, `Secure`, `HttpOnly`, `SameSite=Lax` cookies and no Console grant. Sign out on A via one surface; every personal guard refuses A, while B still works. Test full-page and enhanced CSRF refusal. No device-management UI. |
| FR-IDN-10/11 / SC-05 | With neither buyer nor store profile complete, open identity/privacy settings. In FA/RTL and EN/LTR × light/dark/system, change preferences mid-form without losing input. Check keyboard order, focus, errors, local axe, unrounded AA contrast, no-JS full-page flow and strict CSP. New-number proof alone cannot change identity; both proofs change the number on the same account. Lost or reassigned number requires reviewed, attributable support evidence; no automatic transfer. |
| FR-IDN-12–14 / AC-IDN-4/5 / SC-06/07 | With a **test-only** balance witness of 120 tokens, verify actual end date, exact forfeiture warning/no cash refund, cancel/no write, then explicit confirmation. Unknown balance disables confirmation and offers retry; never substitute zero. Confirm against a published 30-day policy, publish 14 for a different new request, compare both deadlines. Fake clock: day 29 succeeds only on fresh same-number verification; request, wrong code and cancel leave deadline unchanged. Confirming deletion invalidates all previous sessions. Restore on A, then present B's **unchanged, previously working, unexpired cookie**: protected read denied. B must verify afresh; A remains signed in. Exercise this sequence in both projects where prerequisites permit. Without real wallet evidence, the real positive confirmation is deferred, not simulated in the real app. |
| FR-IDN-13–15 / SC-07 | Test the deadline just before, exactly at, and after it (including day 31 for the default). At expiry the old account cannot be restored. Race restore against repeated worker sweeps with a controlled clock. Verify identity-owned anonymisation/audit only when required prerequisites are evidenced; lack of settlement proof leaves final completion pending. An expired date or emitted event alone is not deletion, credit or forfeiture. |
| E2 measurement/privacy | Compare committed outcomes with `auth_prompt_shown`, `auth_code_sent`, `auth_code_failed`, `auth_completed`, `auth_cancelled`, `account_deletion_requested`, `account_restored`, `account_deleted_final`. Check safe originating action, provider/reason, new/returning classification and confirmed balance as applicable. No completion on a failed request or rolled-back write. Inspect redacted diagnostics/telemetry for absence of phones, OTPs, keys, cookies, photo locations, measurements and payment data using synthetic test witnesses. |

## 5. Run the checkpoint on one revision

Run §§2–4 plus the following unfiltered checks. Compare the actual [nextest profiles](../../.config/nextest.toml) and [CI selection](../../.github/workflows/ci.yml) with the delivered targets. Default and CI exclude bootstrap and integration; do not sum their overlapping counts. Verify the identity cases and features explicitly; a skipped conditional CI job is not an integration pass.

```sh
cargo nextest run --locked
just test
cargo nextest run --locked --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --no-fail-fast
cargo nextest run --locked --profile integration --features app/dev-fakes --no-fail-fast
python3 -m unittest discover -s scripts/tests
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo deny check
python3 scripts/check-architecture.py
python3 scripts/check-design-values.py
python3 scripts/check-release-features.py
python3 scripts/check-quality-gates.py coverage --required-only
python3 scripts/check-quality-gates.py mutation
cargo build --release --locked -p app --bin app --no-default-features
(set -e; schema=$(mktemp); trap 'rm -f "$schema"' EXIT; target/release/app openapi > "$schema"; diff -u docs/openapi.json "$schema")
git diff --check
```

Require measured **≥90% lines per delivered `identity` and `kernel`**, and separately per delivered `wallet` and `generation`; record hits/total per crate. `identity: NOT DELIVERED` cannot pass the 002 coverage requirement even if the script exits zero. Other crates report without an invented floor (`python3 scripts/check-quality-gates.py coverage` for all). Mutation testing with reviewed survivors applies to wallet/generation domain rules, not identity. The release graph and optimized image must exclude `mocks`, `fakes`, `dev-fakes`; production must refuse fake selection. The Python deployment suite exercises disposable image processes, not a public deployment. Compare exported OpenAPI from the release executable offline; versioned JSON uses `/api/v1` and problem details, distinct from HTML forms/partials.

For regression traceability run `python3 scripts/check-test-traceability.py --feature-dir specs/001-admin-foundation --mode final`. Its Foundation inventory cannot certify 002. Once 002 has its own ledger and corresponding checker support, run `python3 scripts/check-test-traceability.py --feature-dir specs/002-identity-session-lifecycle --mode partial` during delivery, then `--mode final` for the active checkpoint. Verify named AC/GR drivers, every changed port, service mock/fake witnesses and actual executions; validate preceding work before checking the checkpoint and rerun after sign-off. Missing feature-aware checks are a gap, not grounds to edit 001 or generate a ledger during planning.

## 6. Record deferred and external acceptance separately

| Owner | Evidence still required beyond 002 |
|---|---|
| 003 wallet/payments | Real restricted balance query, same wallet across four surfaces, nonzero confirmation and unavailable-balance refusal. At expiry a pending top-up settles and credits **before** remaining tokens are forfeited exactly once; preserve anonymised financial history, no IRR refund. Only then attest the financial prerequisite. A test double, outbox event or identity audit cannot do so. |
| 004 media, 005 generation, Try It On / Studio / library-project owners | On delivered public and personal screens, run every success/cancel return against the real module: same choices, one Set aside, consent before photo save, no implicit spend. Confirm during running work; let it finish while pending, restore the same account and compare photos/results/projects (including newly finished results); final deletion removes/anonymises identifying content. 008/012 own profile content; 013 owns later notifications. No fake production data, placeholder screen or enabled flag may stand in for these checks. |
| External owners | Physical-device and assistive-technology observations, design review, carrier delivery and approved provider templates/accounts are independent of Chromium and wiremock. Q11 legal review before beta (RK5) is outstanding; tests do not change policy. |

Report **002 engineering**, **cross-feature product acceptance**, and **external/release** decisions separately. Run `python3 scripts/check-release-readiness.py` separately and record its actual status and outstanding GR1–GR9, full J1–J5, launch and restore evidence. A blocked release is consistent with a green feature. Keep production restore **CLOSED**: voluntary end-user account restoration in this guide has no authority over backup restore or independent WORM Test X.
