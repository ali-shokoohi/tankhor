# T408 Checkpoint Report

**T408 COMPLETE — Phase 5 (T366–T408) is fully implemented and verified.**

## A. Task inventory

All 43 authorized tasks are checked `[X]`:

| Task | Status | Delivered |
|---|---|---|
| T366 | ✓ | Pure publication RED drivers |
| T367 | ✓ | Publication domain, exact identity, ABA and terminal states |
| T368 | ✓ | `PublicationRepository` mockability RED |
| T369 | ✓ | Publication port, DTOs and conditional operations |
| T370 | ✓ | Shared generic publication contract and fake RED |
| T371 | ✓ | Transactional `FakePublicationRepository` |
| T372 | ✓ | Approve mock/fake RED drivers |
| T373 | ✓ | Additional Approve fake drivers |
| T374 | ✓ | Approve application service |
| T375 | ✓ | Publish mock RED drivers |
| T376 | ✓ | Publish fake RED drivers |
| T377 | ✓ | Immediate Publish application service |
| T378 | ✓ | SchedulePublish mock RED drivers |
| T379 | ✓ | SchedulePublish fake RED drivers |
| T380 | ✓ | SchedulePublish application service |
| T381 | ✓ | GetPublication mock RED driver |
| T382 | ✓ | GetPublication fake RED driver |
| T383 | ✓ | Read-only GetPublication service |
| T384 | ✓ | ScheduledPublish mock/security RED drivers |
| T385 | ✓ | ScheduledPublish fake/security RED drivers |
| T386 | ✓ | ScheduledPublish execution and cancellation service |
| T387 | ✓ | Rollback mock RED drivers |
| T388 | ✓ | Rollback fake RED drivers |
| T389 | ✓ | Rollback application service |
| T390 | ✓ | Fake published-recovery-policy acceptance |
| T391 | ✓ | Worker service-loop RED |
| T392 | ✓ | Worker crate and durable service loop |
| T393 | ✓ | PostgreSQL publication schema RED |
| T394 | ✓ | Migration `0007_publications.sql` |
| T395 | ✓ | Real publication fixture and fault controls |
| T396 | ✓ | Unchanged generic contract and real PostgreSQL RED drivers |
| T397 | ✓ | `PostgresPublicationRepository` and SQLx metadata |
| T398 | ✓ | Real crash-before-commit acceptance |
| T399 | ✓ | Real lost-commit-acknowledgment acceptance |
| T400 | ✓ | Real publication/audit atomicity acceptance |
| T401 | ✓ | Real published-recovery-policy acceptance |
| T402 | ✓ | Review/publish/schedule HTML RED drivers |
| T403 | ✓ | Publication forms, status partial and FA/EN copy |
| T404 | ✓ | Publication history and rollback HTML RED |
| T405 | ✓ | Publication/version details and rollback routes |
| T406 | ✓ | App worker composition RED |
| T407 | ✓ | Real/fake worker composition and `app worker` command |
| T408 | ✓ | Full Phase 5 verification checkpoint |

T409 remains unchecked and was not started.

## B. TDD evidence

The required behavioral tasks observed intended RED before implementation:

- **T366:** publication tests failed with unavailable publication behavior; GREEN after the pure domain implementation.
- **T368:** `publication_repository_port_is_mockable` failed because the mock lacked required methods; GREEN after the port was implemented.
- **T370:** fake contract failed against the unimplemented repository; GREEN through T371.
- **T372–T389:** mock/fake drivers initially failed because their respective application services or required behavior were absent; each service was then implemented against those drivers.
- **T391:** worker test failed because the worker module/service loop was absent; GREEN through T392.
- **T393:** schema test failed without the publication table/constraints after fixture setup was corrected; GREEN through migration 0007.
- **T396:** real contract failed because `PostgresPublicationRepository` was absent; GREEN through T397.
- **T402:** HTTP tests failed because publication routes/form fragments were absent; GREEN through T403.
- **T404:** rollback test failed because `web::console::publications` was absent; GREEN through T405.
- **T406:** app worker test failed because `app::worker` was absent; GREEN through T407.

Acceptance/setup tasks T390, T395 and T398–T401 did not manufacture RED.

A checkpoint regression also exposed incomplete real payload-sensitive idempotency: a same-ID request with a changed authorized schedule initially returned `Ok`. The shared contract now rejects that payload, and the PostgreSQL adapter compares the complete immutable request payload. Focused real GREEN followed.

Final suites:

```text
cargo nextest run
261 passed, 0 failed, 0 skipped

cargo nextest run --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks
262 passed, 0 failed, 0 skipped

cargo nextest run --profile integration --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks
48 passed, 0 failed, 0 skipped
```

## C. Publication contract

The same generic contract runs against fake and real adapters and covers:

- Exact change, subject, revision, preview, approval and baseline identity.
- ABA `30 → 7 → 30` version-identity invalidation.
- Unrelated-subject isolation.
- Idempotent request/retry and typed payload conflicts.
- Unique approval/publication identity.
- Independent PostgreSQL connection finalization with one completed result.
- Conditional completion/block/cancellation and stale-finalizer rejection.
- Durable pending and retryable blocked requests.
- Bounded due-work selection excluding terminal work.
- Terminal cancellation and linked rescheduling.
- Distinct authorized schedule and actual completion timestamps.
- Read-only and foreign-transaction rejection.

## D. Security authority

Verified on fake services, real PostgreSQL and app worker composition:

- Scheduling captures scheduler ID, current security epoch and exact approver.
- Execution locks and re-reads the scheduler before ordered publication locks.
- Active scheduler with unchanged epoch executes.
- Deactivation, revocation and epoch changes cancel old schedules.
- Deactivate→reactivate and revoke→restore cannot revive old schedules.
- Cancellation is terminal, excluded from due selection and idempotent.
- Cancellation audit failure rolls back cancellation.
- Audit attribution retains the original scheduler and approver with trusted `system_worker` executor attribution.
- A different eligible administrator reschedules through a new publication identity and `reschedules_publication_id`.
- Original cancelled history remains intact.

## E. PostgreSQL evidence

Migration `0007_publications.sql` supplies:

- Unique approval identity and approval/approver matching FK.
- Scheduler, captured epoch and reschedule linkage.
- Conditional pending/blocked/cancelled/completed integrity.
- Terminal cancellation/result fields.
- Due-work partial indexes excluding terminal requests.
- Immutable terminal history and restricted runtime privileges.

Real acceptance results:

- `crash_before_commit_leaves_no_live_change`: PASS.
- `lost_commit_ack_resolves_by_publication_id`: PASS.
- `publication_and_audit_commit_together`: PASS.
- `published_recovery_policy_is_new_requests_only_postgres`: PASS.
- `independent_connections_complete_publication_once`: PASS.

Faults are test-owned wrappers/triggers; no production crash switches were added.

SQLx evidence:

```text
SQLX_OFFLINE=false cargo sqlx prepare --workspace -- --all-targets --all-features
PASS; .sqlx/query-*.json refreshed

SQLX_OFFLINE=true cargo check --workspace --all-targets --all-features
PASS
```

## F. Application and UI

Implemented:

- `Approve`, `Publish`, `SchedulePublish`, `GetPublication`.
- `ScheduledPublish` and `Rollback`.
- Service-only durable worker loop.
- Real/fake app worker composition and graceful command runtime.
- Production rejection of fake adapters.
- CSRF-protected POST/303 review, approval, publication, scheduling and rollback forms.
- Exact hidden revision/preview/approval identity and explicit urgent confirmation.
- UTC/IANA scheduling, Tehran default, Berlin DST gap/overlap rejection and explicit-offset parsing.
- Localized blocked/cancelled presentation and different-admin rescheduling.
- Immutable publication/version history with scheduler/approver/worker attribution.
- FA/EN Fluent parity.
- Rollback creates a new attributed draft; it does not directly mutate live state or rewrite history.

No JSON admin-management endpoint or admin-lifecycle endpoint was added.

## G. Verification gates

All final gates passed:

```text
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo deny check
python3 scripts/check-architecture.py
python3 scripts/check-test-traceability.py --mode partial
python3 scripts/check-release-features.py
python3 scripts/check-design-values.py
SQLX_OFFLINE=true cargo check --workspace --all-targets --all-features
cargo build --release --workspace
git diff --check
```

`cargo deny` completed with advisories, bans, licenses and sources all OK; existing duplicate/unused-wrapper warnings remain non-fatal.

No required test was skipped. Profile-based filtering excluded non-integration binaries during the integration run as configured.

## H. Changes

Changes are grouped by responsibility:

- **`admin`**: publication domain/port; six application services; approval, scheduling, cancellation and rollback audit metadata.
- **`testkit`**: shared publication contract, transactional fake repository, mock/fake/acceptance drivers.
- **`infra-postgres`**: migration 0007, real publication adapter, audit persistence extensions, real fixtures and acceptance tests.
- **`worker`**: new service-only scheduled worker crate and resumption tests.
- **`web`**: publication forms/details/history/rollback, templates and FA/EN localization.
- **`app`**: worker composition, configuration guards and CLI command.
- **Workspace**: worker registration and lockfile.
- **SQLx**: ten new publication/audit query metadata files.
- **`tasks.md`**: exactly T366–T408 changed from `[ ]` to `[X]`.

The T353/T354 attribution remediation and migrations 0003–0006 remain preserved. No known deviations or unverified limitations remain.

The working tree contains the uncommitted Phase 5 implementation for owner review.

## I. Final decision

- **T408: COMPLETE**
- **Phase 5: fully complete**
- **Phase 6: technically ready after owner checkpoint review/commit**
- **First remaining task: T409**
- **No T409+ work was started**
- **No commits, tags, pushes, resets, rebases or other Git history changes were performed**
