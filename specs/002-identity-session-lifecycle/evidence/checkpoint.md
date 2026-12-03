# T086 — Final Feature 002 checkpoint

**Revision:** `059f977421dfe4f858b07c23c675ade2958625be + uncommitted worktree` (the deliverable
dirty tree, 223 changed paths). Toolchain: rustc 1.98.1 · cargo-nextest 0.9.151 · cargo-deny
0.20.2 · sqlx-cli 0.9.0 · pinned Node v26.11.1 (build tree) with the vendored Playwright project.
All Rust gates ran with `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true` except the online SQLx recipes
(`just sqlx-prepare`/`just sqlx-check` against the disposable developer database) and
`cargo deny check` advisory fetch; integration/browser runs used the standing sanitized fixtures
(`env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL`, loopback providers — **no real SMS was
ever sent**). Raw per-gate logs: `/var/lib/tankhor-build-ali/tmp/t086/` (`results.txt` +
per-gate `.log`, retained on the build host, secrets-free by fixture design). 2026-12-03.

## 1. Preconditions

| Check | Result |
| --- | --- |
| Ledger state entering this task | T001–T085 checked (85/86), each with its evidence file cited from `traceability.md`; only this box open |
| 002 pre-check: `python3 scripts/check-test-traceability.py --feature-dir specs/002-identity-session-lifecycle --mode partial` | exit 0 — “structural evidence; test execution remains required” |
| Feature 001 final regression: `… --feature-dir specs/001-admin-foundation --mode final` | exit 0 — **passed unchanged** (incl. the app `dev-fakes` feature-graph fix recorded in [engineering.md](engineering.md)) |
| Reviewer-owned artifacts: `git status --short -- specs/001-admin-foundation/tasks.md specs/002-identity-session-lifecycle/checklists/` | **0 lines** (the 25 unchecked reviewer boxes in `identity-lifecycle.md` are untouched by design; they gate sign-off, not engineering) |
| `git diff --check` / `cargo fmt --all --check` | clean |

## 2. Mandatory engineering gates on this single revision

| Gate | Command form | Exit | Actual result |
| --- | --- | --- | --- |
| Unit/mock/fake/HTTP default run | `cargo nextest run --locked` | 0 | **591/591**, 0 skipped |
| `just test` | `just test` | 0 | **600/600**, 0 skipped |
| CI selection | `cargo nextest run --locked --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --no-fail-fast` | 0 | **600/600** |
| CI + explicit `identity/mocks` | same +`,identity/mocks` | 0 | **600/600** |
| Fixture bootstrap | `cargo nextest run --locked --profile fixture-bootstrap -p testkit` | 0 | **2/2** |
| Workspace lint | `cargo clippy --locked --all-targets --all-features -- -D warnings` | 0 | clean |
| Locked offline workspace **check and build** | `cargo check/build --locked --workspace --all-targets --all-features` | 0 / 0 | both finish |
| Online SQLx prepare + freshness | `just sqlx-prepare`; `git diff` over `.sqlx`; `just sqlx-check` | 0 | metadata regenerated; diff **empty** (0 lines — no drift since T083) |
| Integration — restricted PostgreSQL | `… --profile integration -p infra-postgres --no-fail-fast` | 0 | **92/92** (contracts incl. analytics scan under the restricted role) |
| Integration — all crates incl. wired HTTP journeys | `… --profile integration --features app/dev-fakes --no-fail-fast` | 0 | **109/109** |
| Supply chain | `cargo deny check` | 0 | advisories/bans/licenses/sources ok |
| Release build | `cargo build --release --locked -p app --bin app --no-default-features` | 0 | optimized binary |
| OpenAPI | `target/release/app openapi \| diff -q - docs/openapi.json` | 0 | **byte-identical** to the committed spec |
| Browser — **fake project, unfiltered** | `env -u DATABASE_URL -u E2E_JOURNEY python3 e2e/run-backend.py fake` | 0 | **31/31 passed** (1.8 m) |
| Browser — **real project, unfiltered** | same `… real` | 0 | **25/25 passed** (1.8 m) |
| Python checker tests | `python3 -m unittest discover -s scripts/tests` | 0 | OK |
| Architecture / design values / release features | `scripts/check-architecture.py`, `check-design-values.py`, `check-release-features.py` | 0 ×3 | context-crate purity, token-only visuals, no fakes in release features |
| Coverage floors | `python3 scripts/check-quality-gates.py coverage --required-only` | 0 | **identity 1974/2160 = 91.39% PASS · kernel 237/256 = 92.58% PASS** (other crates report-only, recorded in [quality.md](quality.md)) |
| Mutation | `python3 scripts/check-quality-gates.py mutation` | 0 | wallet + generation **NOT DELIVERED — no mutation claim made** (identity mutation is not claimed anywhere, per T084 wording) |

No gate was filtered, skipped or substituted for the intended driver; counts are the actual
nextest/Playwright summaries. The §4/§5 detail per quickstart section for the T083 revision is in
[engineering.md](engineering.md); this table re-proves every mandatory gate on the **final**
revision (which additionally contains T084's 24 new in-crate identity test targets and the T085
evidence files).

## 3. FR/AC/SC/port/service/owner validation

`traceability.md` carries the executed-witness index: every checked task T001–T085 maps to its
named drivers with command/exit/selected/executed rows on this revision lineage; the structural
checker validates the full FR/AC/SC table, port-contract rows (each port: mock + fake + shared
contract on fake **and** real adapter, contract-green-before-adapter order), service pairs
(IDENTITY_SERVICES 25/29/32/43/51/54/58/66/69/72/76 → drivers green) and the 80→82 / 81→82
driver/implementation mapping — all validated by the exit-0 partial above and the final-mode rerun
below. Owner-facing acceptance summaries: [us1.md](us1.md) · [us2.md](us2.md) · [us3.md](us3.md) ·
[us4.md](us4.md).

## 4. Actual status after marking T086 (filled immediately post-box)

- `… --mode final` rerun after this box: **exit 0 — “traceability final: passed (structural
  evidence; test execution remains required)”** (recorded in `/var/lib/tankhor-build-ali/tmp/t086/results-final.txt`).
- Re-verification hygiene after the final edit set (this file + the checkbox): `cargo fmt --all --check`
  exit 0; `git diff --check` exit 0; reviewer/001 guards 0 lines.

## 5. Disposition — deliberately separate claims

1. **Feature 002 engineering acceptance:** complete on this revision — all 86 tasks checked with
   executed evidence above and in the per-task files.
2. **Cross-feature product acceptance:** NOT claimed — downstream owners run their named tests
   (003 wallet, 004/005/011, 007/008/009/010/012/014, 013 notifications) per
   [handoffs.md](handoffs.md).
3. **External / release disposition:** `python3 scripts/check-release-readiness.py` **exit 1** —
   guardrails 9/9 BLOCKED (none 002-owned), journeys J1–J5 BLOCKED, 35 launch-checklist items
   open, restore blockers 8/8 BLOCKED, full product BLOCKED; physical/assistive sweeps, carrier
   templates (RK3 real-world) and legal pre-beta review (RK5) remain external.
   **The production restore gate stays CLOSED.** No 002 evidence above authorizes launch; the
   uncommitted tree is the deliverable — no commit, tag, push or deploy was performed.
