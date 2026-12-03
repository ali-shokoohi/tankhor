# T083 — quickstart §2–5 engineering gates on one revision

**Revision:** `059f977421dfe4f858b07c23c675ade2958625be + uncommitted worktree` (the
deliverable dirty tree). Every command below ran against that single revision on
2026-12-03, pinned toolchain (rustc 1.98.1, cargo-nextest 0.9.151, cargo-deny 0.20.2,
sqlx-cli 0.9.0), with `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true` except the two online
SQLx recipes (§3) and `cargo deny check` advisory fetch. No gate was filtered, skipped or
substituted; counts are the actual nextest/Playwright summaries.

## §2 — port and service drivers (recorded per task; representative executions)

- The double-RED discipline (mockall positive interactions, then shared-`FakeStore`
  behaviour) and every executed RED/GREEN chain live in the per-task evidence files cited
  from `traceability.md`; the checker (`--mode partial`, exit 0 below) is the index.
- Real SMS adapters are driven by the same shared contract as the fakes:
  `cargo nextest run --locked -p infra-sms --test kavenegar --test sms_ir` passed inside
  the default run (532/532) with wiremock loopback — no real carrier traffic.
- `cargo nextest run --locked -p identity --all-features` → **11/11** (§5 default run
  plus this targeted selection during T080–T082 loops).
- `cargo nextest list --locked -p testkit --features fakes` resolves the actual 002 target
  names; `--test identity_events`, `--test integration_identity_phone_http` etc. were each
  executed focused and green (witness rows in `traceability.md`).

## §3 — schema, permissions, commits

| Command | Exit | Result |
| --- | --- | --- |
| `cargo nextest run --locked --profile fixture-bootstrap -p testkit` | 0 | 2/2, 0 skipped |
| `just sqlx-prepare` (online, disposable DB, migration→preparation roles) | 0 | workspace metadata regenerated |
| `git status --short -- .sqlx` | 0 | 4 **new** files, zero modified/deleted |
| `just sqlx-check` (online `prepare --check` + offline all-target all-feature check) | 0 | metadata fresh |
| `SQLX_OFFLINE=true cargo check --locked --workspace --all-targets --all-features` | 0 | clean |
| `SQLX_OFFLINE=true cargo build --locked --workspace --all-targets --all-features` | 0 | clean |
| `cargo nextest run --locked --profile integration -p infra-postgres --no-fail-fast` | 0 | **92/92**, 0 skipped — every case runs on its own migrated DB as the restricted `tankhor_fixture_runtime` role (DDL/privilege refusals are contract assertions) |

New metadata reviewed individually (all four are `crates/infra-postgres/src/identity.rs`
macros of delivered 002 code, previously un-cached): `SELECT id,deadline FROM
identity_deletions WHERE status='pending' AND deadline <= $1 …` (finalize sweep),
`INSERT INTO identity_accounts (id,phone_digest,encrypted_phone,state,generation,
phone_version,version,locale,theme)` (T069 preferences), `INSERT INTO identity_deletions
(id,account_id,operation_key,accepted_at,deadline,setting_version,disclosed)` (T050),
`SELECT pg_advisory_xact_lock(1413566027, 2)` (deletion slot lock). No hand-editing; the
002 analytics adapter deliberately uses runtime `sqlx::query` so it needs none.

## §4 — delivered HTML in isolated browsers

| Command | Exit | Result |
| --- | --- | --- |
| `node e2e/node_modules/playwright/cli.js test -c e2e/playwright.config.ts --project=fake --list` | 0 | **31 tests in 14 files**, includes every `identity_*` title and `setup/identity-fixture` |
| same `--project=real --list` | 0 | **25 tests in 10 files**, same identity titles |
| `unshare -Urn … --project=setup` | 0 | 7/7 (isolated bridge + vendored axe + browsers) |
| `env -u DATABASE_URL -u E2E_JOURNEY python3 e2e/run-backend.py fake` (unfiltered) | 0 | **31 passed** (1.7 m), fresh in-memory app per test |
| `env -u DATABASE_URL -u E2E_JOURNEY python3 e2e/run-backend.py real` (unfiltered) | 0 | **25 passed** (1.8 m), private template + fresh clone per test, restricted credentials, off-host IPv4+IPv6 probes fail closed |

Identity journeys executed unfiltered in both projects: `identity_signin` 4/4,
`identity_sessions` 2/2, `identity_lifecycle` 1/1, `identity_settings` 4/4,
`identity_accessibility` 6/6 (T079/T081/T082 chains). Provider codes were the digits
captured from the loopback receivers and typed into the real forms (fake: synthetic
capture socket; real: wiremock receiver slots); acceptance of a wire request alone was
never treated as sign-in. Diagnostics kept provider slot + counts only.

## §5 — checkpoint inventory

| # | Command | Exit | Counts / notes |
| --- | --- | --- | --- |
| 1 | `cargo nextest run --locked` | 0 | **532/532**, 0 skipped (default profile excludes bootstrap/integration) |
| 2 | `just test` | 0 | **541/541** (`app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks,identity/mocks`) |
| 3 | `cargo nextest run --locked --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --no-fail-fast` | 0 | **541/541** |
| 4 | same with `identity/mocks` appended (CI "Fast tests" form) | 0 | **541/541** — identity mocks feature verified in the CI inventory, not skipped |
| 5 | `cargo nextest run --locked --profile integration --features app/dev-fakes --no-fail-fast` | 0 | **109/109**, 0 skipped (infra-postgres 92 + app journeys incl. both phone HTTP journeys via the operator Python venv + admin integration). CI's conditional jobs (fixture-bootstrap, shared integration) were executed locally, unconditionally |
| 6 | `python3 -m unittest discover -s scripts/tests` | 0 | all green incl. deployment-suite policy tests |
| 7 | `cargo fmt --check` | 0 | clean |
| 8 | `cargo clippy --locked --all-targets --all-features -- -D warnings` | 0 | clean |
| 9 | `cargo deny check` | 0 | advisories/bans/licenses/sources pass |
| 10 | `python3 scripts/check-architecture.py` | 0 | context crates stay vendor-free; adapters/web/worker rules hold |
| 11 | `python3 scripts/check-design-values.py` | 0 | tokens only |
| 12 | `python3 scripts/check-release-features.py` | 0 | release graph excludes `mocks`/`fakes`/`dev-fakes` |
| 13 | `python3 scripts/check-quality-gates.py coverage --required-only` | **1** | `kernel: 237/256 (92.58%) PASS`; `identity: 423/2160 (19.58%) FAIL`. wallet/generation print `NOT DELIVERED` (report-only). See disposition below |
| 14 | `python3 scripts/check-quality-gates.py mutation` | 0 | `wallet: NOT DELIVERED; mutation evidence outstanding`, same for generation — vacuous exit, **no mutation pass is claimed** for any crate (identity mutation is out of policy per quickstart §5) |
| 15 | `cargo build --release --locked -p app --bin app --no-default-features` | 0 | optimized binary built |
| 16 | `target/release/app openapi > $schema; diff -u docs/openapi.json $schema` | 0 | exported schema identical to `docs/openapi.json` |
| 17 | `git diff --check` | 0 | clean |
| 18 | `python3 scripts/check-test-traceability.py --feature-dir specs/001-admin-foundation --mode final` | 0 | Foundation regression inventory passes (after the disclosed composition fix below) |
| 19 | `python3 scripts/check-test-traceability.py --feature-dir specs/002-identity-session-lifecycle --mode partial` | 0 | 002 ledger inventory + witness rows valid |
| 20 | `git status --short -- specs/001-admin-foundation/tasks.md specs/002-identity-session-lifecycle/checklists/` | 0 | empty — 001 ledger and the 25 reviewer-owned 002 boxes untouched |

## Coverage gate disposition (row 13)

`check-quality-gates.py` measures each delivered crate with
`cargo llvm-cov nextest -p <crate> --all-features`, i.e. only tests **inside** that
package. Feature 002's application services are driven from `testkit`
(mock/fake/contract/integration suites — 309 fake-suite tests plus 109 integration cases),
so the identity-package measurement covers domain and port shapes but not the service
bodies the drivers exercise. The kernel floor passes (237/256) exactly as recorded at
001 T484/T491, where identity coverage was itself listed as outstanding.

This gate failure is recorded, not waived: T084 owns raising measured `identity` lines to
the decided ≥90% floor (in-package unit tests over `identity::domain` and
`identity::application`) and recording hits/total here and in `quality.md`. `python3
scripts/check-quality-gates.py coverage --required-only` must exit 0 before T086 can
declare all mandatory gates green on one revision.

## Disclosed deviations found and fixed during this checkpoint

1. **`app/dev-fakes` now includes `identity/mocks`.** 001's final graph invariant
   (`check-test-traceability.py --mode final`) requires every delivered context crate's
   `mocks` feature to be reachable through `app/dev-fakes`; it held at 001 sign-off
   because `identity` did not exist. First run of row 18 failed with
   `fake feature graph lacks explicit app/testkit/context test features`
   (cargo tree showed `identity … FEATURES: default` under `--features app/dev-fakes`).
   The composition root was extended rather than weakening the Foundation checker.
   Rows 2–4 and 18 were re-run after the edit: all green; no behaviour depends on the
   extra feature beyond availability of `Mock*` types in dev builds.
2. **Four new `.sqlx` files** were required (§3) — first workspace-wide online prepare
   since those macros landed; existing metadata unchanged (empty `git diff -- .sqlx`).
3. The 001-era browser flake noted during T082 (`browser_dialog_returns_focus_without_traps`
   protocol race) did not recur: the unfiltered fake pass above is 31/31 on first
   execution.

**Gate set status at this revision:** all rows pass except row 13, whose failure is the
delivered-but-unmeasured `identity` coverage, scheduled as T084's own work.
