# Feature 002 Baseline Evidence (T001)

Recorded before any Feature 002 code or script changes on baseline revision `566009ff47316a1eec05496b17505d5b34bc3ac0`.

## 1. Active Feature, Source Inventory & Existing Tree

- **Workdir:** `/home/ali/Projects/self/tankhor`
- **Git HEAD:** `566009ff47316a1eec05496b17505d5b34bc3ac0`
- **Active feature (`.specify/feature.json`):** `{"feature_directory":"specs/002-identity-session-lifecycle"}`
- **Existing uncommitted tree (`git status --short`):**
  - `?? specs/002-identity-session-lifecycle/` (preserved untouched; 001 artifacts untouched)
- **Authoritative sources (`docs/README.md`):**
  - `docs/tankhor-prd.md` (2.0.1)
  - `docs/tankhor-technical-spec.md` (4.1.1)
  - `docs/tankhor-decisions-qa.md` (Q01–Q41 final)
  - `docs/tankhor-rust-implementation-pack.md`
  - Active feature artifacts: `spec.md`, `plan.md`, `tasks.md` (86 tasks, T001–T086), `data-model.md`, `research.md`, `quickstart.md`, `contracts/{ports,lifecycle,web}.md`.
- **Checklists (read-only gate; markers untouched):**
  - `checklists/requirements.md`: 16/16 checked (PASS)
  - `checklists/identity-lifecycle.md`: 0/25 checked (reviewer-owned requirements-quality questions; owner explicitly authorized proceeding while leaving checkboxes untouched)

## 2. Pinned Toolchain & Host Prerequisites

| Tool / Prerequisite | Observed Version / Status | Expected (`docs/development.md`) | Notes |
| --- | --- | --- | --- |
| `rustc` / `cargo` | `1.98.1` (`48a229cea`, `797e8a9bc`) | `1.98.1` (edition 2024) | Match |
| `rustfmt` / `clippy` / `llvm-tools` | Installed on `1.98.1` (`rustfmt 1.9.0-stable`, `clippy 0.1.98`) | Installed on `1.98.1` | Match |
| `cargo-nextest` | `0.9.151` (`6b3f99457`) | `0.9.151` exact | Match |
| `sqlx-cli` | `0.9.0` | `0.9.0` | Match |
| `cargo-deny` | `0.20.2` | `0.20.2` | Match |
| `cargo-llvm-cov` | `0.9.1` | `0.9.1` | Match |
| `cargo-mutants` | **NOT INSTALLED** (`error: no such command: mutants`) | `27.1.0` | Noted: `python3 scripts/check-quality-gates.py mutation` passes today because `wallet` and `generation` are `NOT DELIVERED`; mutation does not apply to `identity`. |
| `just` | `1.59.0` | `1.59.0` | Match |
| `python3` | `3.14.10` | Python 3 (3.14 verified) | Match |
| `node` / `npm` | `v26.13.1` / `12.2.3` | `26.11.1` / `11.20.0` | Minor patch/newer version present; `e2e/node_modules` installed and Playwright setup passes. |
| Docker Engine / Compose | `29.10.0` / `5.8.0` (daemon active) | `29.x` / `v5.x` | `postgres:16` and `postgres:16-alpine` cached locally |
| `psql` / `createdb` / `dropdb` | `18.7` | PostgreSQL client tools | Available |
| `openssl` / `socat` / `ip` / `unshare` | `4.1.0` / `1.8.1.3` / `iproute2-7.3.0` / `util-linux 2.42.4` | Required Linux isolation tools | User/network namespace (`unshare -Urn`) verified working |
| Chromium headless shell | `/tmp/opencode/tankhor-pw-browsers/chromium_headless_shell-1255` (`159.0.8154.6`) | Provisioned before offline namespace | Verified by `--project=setup` |
| `TANKHOR_TEST_OPERATOR_PYTHON` | Unset in baseline shell (`/tmp/opencode/t474-operator.aak6nNzh/` present on host) | Required for full 001 integration operator fixture | Verify/export when running full integration profile at T083 |

## 3. Baseline Command Results & Discovery

| Check | Command | Mode / Features | Exit | Result & Counts |
| --- | --- | --- | --- | --- |
| Lockfile / offline metadata | `cargo metadata --offline --locked --format-version 1 > /dev/null` | `--offline --locked` | 0 | PASS (offline graph resolves) |
| Offline workspace check | `SQLX_OFFLINE=true cargo check --locked --workspace --all-targets --all-features` | `SQLX_OFFLINE=true --locked --all-targets --all-features` | 0 | PASS (0 errors) |
| Fixture runner tool | `just test-tools` (`cargo build -p testkit --bin fixture-runner`) | default | 0 | PASS |
| Baseline 001 final trace | `python3 scripts/check-test-traceability.py --feature-dir specs/001-admin-foundation --mode final` | `--mode final` | 0 | `traceability final: passed (structural evidence; test execution remains required)` |
| Mutation gate baseline | `python3 scripts/check-quality-gates.py mutation` | `mutation` | 0 | `wallet: NOT DELIVERED; generation: NOT DELIVERED` |
| Isolated Postgres bootstrap | `unset DATABASE_URL TANKHOR_MIGRATION_DATABASE_URL E2E_JOURNEY && SQLX_OFFLINE=true cargo nextest run --locked --profile fixture-bootstrap -p testkit` | `--profile fixture-bootstrap` | 0 | PASS: 2 run, 2 passed, 0 skipped (`postgres_fixture_startup_is_idempotent_and_waits_for_readiness`, `fixture_roles_are_idempotent_and_runtime_is_not_owner`) |
| `testkit` fakes discovery | `cargo nextest list --locked -p testkit --features fakes` | `-p testkit --features fakes` | 0 | 200 tests discovered across existing Foundation targets |
| Playwright discovery | `node e2e/node_modules/playwright/cli.js test -c e2e/playwright.config.ts --list` | all projects | 0 | 25 tests in 9 files (`setup`, `fake`, `real`) |
| Isolated Chromium/axe/bridge setup | `PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers unshare -Urn bash -c 'ip link set lo up && node e2e/node_modules/playwright/cli.js test -c e2e/playwright.config.ts --project=setup'` | `--project=setup`, offline loopback-only namespace | 0 | PASS: 7 run, 7 passed (`axe-local.spec.ts` 1/1 + `bridge-browser.spec.ts` 6/6) |

*Operational note for the planning baseline:* Initial `fixture-bootstrap` run hit `ENOSPC` on `/home`; disk space was freed by the owner (>40 GiB available) and the subsequent bootstrap and setup runs completed cleanly with zero errors.

## Implementation-entry rerun (T001)

The preceding sections describe the historical planning baseline. The following were observed afresh from `/home/ali/Projects/self/tankhor` at `059f977421dfe4f858b07c23c675ade2958625be`, before Feature 002 implementation. The only initial worktree change was ` M specs/002-identity-session-lifecycle/tasks.md` (T001 and T002 reopened); no untracked files. `git diff --check` passed. The active feature remained `specs/002-identity-session-lifecycle`; `.specify/extensions.yml` was absent. The prerequisite script returned the absolute feature directory plus `research.md`, `data-model.md`, `contracts/`, `quickstart.md` and `tasks.md`. The authority and checklist inventory above was reverified. The owner authorised proceeding with the 25 reviewer questions unchecked; both checklists and the accepted 001 ledger were unchanged.

Tools: Rust/Cargo 1.98.1 (`48a229cea` / `797e8a9bc`) with rustfmt, clippy and llvm-tools; nextest 0.9.151 (`6b3f99457`); SQLx CLI 0.9.0; cargo-deny 0.20.2; cargo-llvm-cov 0.9.1; just 1.59.0; Python 3.14.10; Docker Engine 29.10.0 and Compose 5.8.0; PostgreSQL client 18.7 (`psql`, `createdb`, `dropdb`); OpenSSL 4.1.0, socat 1.8.1.3, `ip` and working user/network namespaces. The private operator interpreter imports `rfc8785` 0.1.4 and remains opt-in for full integration. The default Node/npm pair differed from the pin; the official Node archive passed release SHA-256 verification and its private `bin/` reports **26.11.1 / 11.20.0**. The locked npm install used that pair. Tests used only owned disposable PostgreSQL or an isolated loopback-only browser namespace.

| Mode / command | Exit | Observed result |
|---|---:|---|
| `.specify/scripts/bash/check-prerequisites.sh --json --require-tasks --include-tasks` | 0 | Feature and inventory resolved; 86 ledger tasks. |
| `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo metadata --locked --format-version=1 --all-features` | 0 | 514 resolved packages, 10 workspace members; no `identity` member yet. `Cargo.lock` and `e2e/package-lock.json` tracked; last migration `0015_maintenance_auth_purpose.sql`. |
| `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo check --locked --workspace --all-targets --all-features -q` | 0 | Existing targets compiled offline; no test bodies. |
| `SQLX_OFFLINE=true just test-tools` | 0 | Built `testkit`'s fixture runner. |
| `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked --profile fixture-bootstrap -p testkit` | 0 | 2 selected, 2 passed: `postgres_fixture_startup_is_idempotent_and_waits_for_readiness`, `fixture_roles_are_idempotent_and_runtime_is_not_owner`. Passed on first execution of this rerun. |
| `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest list --locked -p testkit --features fakes --message-format json` | 0 | 200 Foundation cases discovered; zero executed by listing. |
| `npm ci --offline --no-audit --prefix e2e`; Playwright `install chromium --only-shell`; Playwright `test -c e2e/playwright.config.ts --list` | 0 | 5 locked packages installed; Playwright 1.65.1, cached Chromium headless shell 1255 (159.0.8154.6), 25 discovered cases in 9 files; zero executed by listing. |
| `PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers unshare -Urn sh -c 'ip link set lo up && exec node e2e/node_modules/playwright/cli.js test -c e2e/playwright.config.ts --project=setup'` | 0 | 7 selected, 7 passed with pinned Node/npm: local axe and six bridge cases. No end-user acceptance cases exist at baseline. |
| `python3 scripts/check-test-traceability.py --feature-dir specs/001-admin-foundation --mode final` | 0 | Final structural regression passed; no additional 001 behavioral claims. |
| `python3 scripts/check-quality-gates.py mutation` | 0 | Wallet and generation reported `NOT DELIVERED`; no mutation test executed. |

`cargo-mutants` was initially absent and unavailable in the offline cache. `cargo install --locked --version 27.1.0 --root <private-temp> cargo-mutants` installed it in a disposable directory; `cargo mutants --version` with that `bin/` on `PATH` exited 0 and reported `27.1.0`. This was a tool check, not a mutation run.

Fixture commands cleared inherited database/selection settings; browser setup also cleared proxy settings. None of these checks exercised Feature 002 behavior.
