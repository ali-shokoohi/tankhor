# T084 — measured quality gates: coverage and mutation

**Revision:** `059f977421dfe4f858b07c23c675ade2958625be + uncommitted worktree`,
2026-12-03, offline pinned toolchain. Measurement tool: `scripts/check-quality-gates.py`
(policy checker from 001 T483/T484; per-crate floor 90% lines for delivered REQUIRED
crates only).

## Required floors (`coverage --required-only`) — exit 0

| Crate | Lines covered/total | Percent | Verdict |
| --- | --- | --- | --- |
| identity | **1974/2160** | 91.39% | **PASS (≥90%)** |
| kernel | **237/256** | 92.58% | **PASS (≥90%)** |
| wallet | — | — | `NOT DELIVERED; coverage evidence outstanding` |
| generation | — | — | `NOT DELIVERED; coverage evidence outstanding` |

Command: `python3 scripts/check-quality-gates.py coverage --required-only` → **exit 0**.
The identity package now runs **70 tests** (`cargo nextest run --locked -p identity
--all-features` → 70/70, 0 skipped).

Reaching the floor was test-only work: thirteen in-crate test targets were added under
`crates/identity/tests/` — eleven are direct mirrors of the T0xx `testkit` mock drivers
(same public ports and assertions, retargeted into the package so `-p identity`
measurement sees the service logic), plus `application_services.rs` (every builder hands
the identical injected ports; each delegation, `check_origin` accept/mismatch/expiry,
`retry_seconds` clamping, the full `change_context` grant/refusal matrix and
`support_context` lock-then-rollback incl. the non-Active arm) and
`application_send_observations.rs` (resend cooldown without charge, PendingRestore
binding, all `observe`/presentation dispatch states, lost-reservation conflict with
rollback, and concurrent-challenge re-observation). No production file changed for
coverage; the authoritative `testkit` witnesses remain the ones cited by
`traceability.md`, and no assertion there was weakened or moved.

## Mutation (`scripts/check-quality-gates.py mutation`) — exit 0, no pass claimed

Printed verbatim:

```
wallet: NOT DELIVERED; mutation evidence outstanding
generation: NOT DELIVERED; mutation evidence outstanding
```

Both mutation-policy crates are undelivered, so the exit is vacuous. **No mutation
result is claimed for identity** (identity mutation is outside the quickstart §5 policy)
and no survivor review exists or was invented.

## Other crates — report only, no invented floor

`python3 scripts/check-quality-gates.py coverage` (bare all-crate form) cannot complete
mechanically; measured per crate with the script's identical arithmetic, two disclosed
profile adaptations (below):

| Crate | Lines | Percent | Invocation note |
| --- | --- | --- | --- |
| admin | 6530/11655 | 56.0% | script form |
| app | 764/2670 | 28.6% | script form (integration-only journeys excluded by the default filter) |
| infra-auth | 638/695 | 91.8% | script form |
| infra-postgres | 2135/2617 | 81.6% | **disclosed adaptation:** the script's bare `-p infra-postgres --all-features` default-profile run has zero selectable tests (every binary is integration-gated; nextest exit 4 `no tests to run`). Measured with the same command under `--profile integration`, fixture services provided per the owned fixture contract |
| infra-sms | 245/269 | 91.1% | script form |
| infra-system | 43/44 | 97.7% | script form |
| testkit | 9145/10648 | 85.9% | script form |
| web | 6837/8191 | 83.5% | **disclosed adaptation:** bare `-p web --all-features` fails to compile two pre-existing 001 test targets (`publication_blocked`, `auth_progressive` import `admin/mocks` items that `-p`-local `--all-features` cannot enable; the workspace-wide CI gate form compiles clean — same quirk recorded in the T078 evidence). Measured with the suite's own `-p web --features admin/mocks` |
| worker | 29/35 | 82.9% | script form |

These carry no floor; they are recorded because quickstart §5 asks for them.

## Disclosed side effects of the coverage work

1. **Default-run counts shifted:** the new `required-features = ["mocks"]` identity test
   targets build in any workspace run where `identity/mocks` is unified on (web's
   dev-deps already enable it): `cargo nextest run --locked` 532 → **591/591**, `just
   test` 541 → **600/600**, and the two CI-profile forms gained identically. T086
   re-records all gates on the final revision.
2. **`Cargo.lock` refreshed** by the first unlocked resolve after adding identity's
   dev-dependency edges (admin/kernel mocks features, tokio). The re-resolution also
   moved `cssparser-macros 0.7.1`'s `syn` edge 2.0.119 → 3.0.9 (local index, manifest
   compatible). Every subsequent `--locked` build, the workspace clippy gate and
   `cargo deny check` pass on the refreshed lock.
3. `cargo llvm-cov` prints `error: cannot clean
   /var/lib/tankhor-build-ali/coverage: missing or invalid CACHEDIR.TAG` before each
   package (protective refusal to wipe the shared build-root path derived from
   `.cargo/config.toml`). It is non-fatal: the run proceeds with a full instrumented
   rebuild, which is also why the measurement is slow. Not a test failure.

**Gate status:** required floors pass; mutation applies to no delivered crate; report-only
crates recorded as measured.
