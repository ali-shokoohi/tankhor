# Phase 6 / US4 checkpoint report (T409–T438)

Status: **COMPLETE**. No blockers. T439 not started. Nothing committed; the owner reviews and commits.

## A. Tasks completed

T409–T438 (all ticked `[X]` in `specs/001-admin-foundation/tasks.md`).

## B. Evidence (task · test · red reason · green)

| Tasks | Test / scope | Red reason | Green |
| --- | --- | --- | --- |
| T409–T417 | Typed audit search, authorized mock/fake search, OTP request/verify audit events, rollback | Missing `OtpRequested`/`PrimaryVerified` actions, search service and atomic append | testkit and admin suites green (150/150 featured testkit) |
| T418 | Real action inventory (all 15 actions, retry identity, redaction, scheduled-cancellation attribution) | Real regression/acceptance test, no artificial red | 1/1 |
| T419–T425 | OTP request/verify, passkey, TOTP, enrollment, invitation, recovery on real PostgreSQL | Real regression/acceptance tests | 1/1 each |
| T426–T431 | Draft, preview, approval, schedule, publication/cancellation, rollback on real PostgreSQL | Real regression/acceptance tests (T429 exposed the schedule-request audit shape, fixed by migration 0009; T431 fixture column corrected) | 1/1 each |
| T432–T433 | `audit_entries_cannot_be_edited_or_deleted`, `audit_search_requires_current_admin` | `E0432 unresolved import web::console::audit` | 2/2 |
| T434–T435 | `diagnostics_redact_synthetic_auth_and_payment_canaries` | `E0432 unresolved import app::telemetry`; a deliberately leaky layer also made the test fail (canary leaked) | 1/1 integration; app dev-fakes 4/4 |
| T436–T437 | `problem_responses_never_echo_secret_canaries` | `guard problem leaked 989120000001` (problem `instance` echoed the request path) | web suite 43/43 |
| T438 | Full checkpoint gates | n/a | see D |

## C. Files changed by crate (57 paths, uncommitted)

- admin: 7 (audit domain actions and metadata, search/OTP services)
- app: 6 (`telemetry.rs`, `main.rs`, `lib.rs`, regression tests)
- infra-postgres: 20 (audit repository, migrations 0008 and 0009, integration tests and support fixtures)
- testkit: 10 (fakes and contract suite for audit)
- web: 11 (read-only `/console/audit`, templates, locales, `problem.rs`, tests)
- Workspace: `Cargo.toml`, `Cargo.lock`, `specs/001-admin-foundation/tasks.md`

## D. Checkpoint command results

- `just test`: 270/270
- `cargo nextest run`: 269/269
- `cargo nextest run --profile integration` (with features): 63/63
- `cargo fmt --check`: clean
- `cargo clippy --all-targets --all-features -- -D warnings`: clean
- `cargo deny check`: advisories, bans, licenses and sources ok (pre-existing axum unmatched-wrapper warning)
- check-architecture, check-test-traceability (partial), check-release-features, check-design-values: pass
- `git diff --check`: clean
- `cargo sqlx prepare --workspace --check` and SQLx offline check: pass
- OpenAPI regeneration: identical to `docs/openapi.json`
- `cargo build --release --workspace`: pass
- Not run: `cargo llvm-cov nextest`, `cargo mutants` (not required by the T438 task text)

Restricted-role and trigger results (`integration_audit_guards`): `runtime_cannot_update_delete_or_truncate_audit`, `audit_guards_reject_privileged_dml` and `runtime_cannot_disable_guards_or_assume_owner` all PASS.

AC-ADM-021 to AC-ADM-025 are confirmed on fakes and real adapters.

## E. Deviations (owner-approved)

1. Added `tracing = "0.1"` and `tracing-subscriber` (`registry` feature only) for T434/T435.
2. `crates/app/tests/foundation_fake_serve.rs`: the original assertion that `absent_audit` returns 404 became obsolete once T433 delivered `/console/audit`. Anonymous GET now returns 401 with `Cache-Control: no-store`. The 404 checks for settings, flags and api_settings are unchanged.
3. `integration_totp_race.rs`: audit count assertion strengthened from 1 to 3 (exactly one each of `SignedIn`, `OtpRequested`, `PrimaryVerified`).
4. `verify_code_form.rs`: now expects actions `[OtpRequested, PrimaryVerified]` instead of an empty audit log.
5. Migration 0009 added after real SQL showed schedule requests lack worker execution fields.
6. Backticks were removed from the RED notes of T409, T414 and T416 in `tasks.md` so the traceability checker passes.
7. Disk-space incidents were resolved by deleting regenerable build artifacts only, with debug info disabled for large builds.

## F. Open questions / blockers

None.

## G. Next task

T439 (Phase 7), awaiting the owner's review and commit.
