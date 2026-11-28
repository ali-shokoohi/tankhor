# Phases 1–2 · build an honest test environment before adding stories

Each row is a primary assignment. The ledger records the named RED/implementation pairs; this map explains why they are separate. Read [T032 and T104 in the task ledger](../tasks.md) for what had actually been delivered at those checkpoints.

## Phase 1 · workspace, fixtures and CI

| Tasks | Lesson | Primary guide |
|---|---|---|
| T001–T003 | Verify pinned tool executables, inherit workspace lints, keep a missing compiler separate from a failing driver. | [Toolchain](../../../docs/development.md) |
| T004–T007 | Exercise forbidden edges with disposable manifests; use both dependency bans and architecture checks so a renamed dependency cannot hide an adapter. | [Ports][ports] |
| T008–T009 | Stage nextest profile selectors alongside real binaries. An empty profile proves loadability only. | [Quality][quality] |
| T010–T012 | Prepare the launcher, then test exact resource ownership and loopback endpoint checks before any reuse. | [SQL fixtures][pg] |
| T013–T016 | Bootstrap tests own their own resources; wait for authenticated SQL readiness and provision separate roles idempotently. | [SQL fixtures][pg] |
| T017–T021 | Export only matching ready endpoints; serialize independent runs with a verified nextest ancestor and start identity. Smoke consumes setup rather than creating a second server. | [SQL fixtures][pg] |
| T022–T025 | Direct Cargo/IDE tests need child-only environment and guard lifetime; discovery and bootstrap must not recursively launch. Cleanup is exact-scope and refuses an active owner. | [Integration fixture contract](../contracts/integration-fixtures.md) |
| T026–T029 | Developer Compose is not the nextest stack. Distinguish local service health from CI job selection, bootstrap ordering and cleanup on failure. | [Toolchain and operations](../../../docs/development.md) |
| T030–T032 | Partial trace checks completed work only. Check actual runner invocations and exclusions before reporting local CI equivalence. | [Quality][quality] |

## Phase 2 · kernel, safe composition and web/API base

| Tasks | Lesson | Primary guide |
|---|---|---|
| T033–T038 | Reject non-v7 internal IDs, derive writing direction from locale, map infrastructure failures to sanitized domain categories. | [Kernel sources](../../../crates/kernel/src) |
| T039–T040 | Feature-gate testkit targets explicitly; put service interactions in testkit rather than creating a context dependency cycle. | [Ports][ports] |
| T041–T044 | Clock is an async mockable dependency; deterministic advance/set in the fake does not imply monotonic real wall time. | [Ports][ports] |
| T045–T048 | Drive deterministic ID exhaustion, version and uniqueness without expecting identical real/fake UUID values. | [Ports][ports] |
| T049–T052 | Opaque store-bound handles consume commit/rollback once. Check foreign handles, visibility, drops and unknown outcomes in the shared contract. | [Ports][ports] |
| T053–T054 | Assert read-only begin, exact collaborator calls and rollback on failure, then check the fake store for leaks. | [Health UoW driver](../../../crates/testkit/tests/application_health_uow.rs) |
| T055–T058 | Real system clock and ID generator run the same contracts as their fakes without storage or network. | [Ports][ports] |
| T059–T062 | Real UoW and per-case SQLx isolation need restricted runtime and independent reader connections; successful assertions are not cleanup. | [SQL fixtures][pg] |
| T063–T066 | Choose one complete backend before resource acquisition; production rejects fake, and the release graph must exclude it. | [Composition and feature gates][quality] |
| T067–T072 | Generate CSS from the semantic token source; validate unrounded declared color pairs without claiming rendered contrast. | [Console presentation][a11y] |
| T073–T076 | Fluent parity includes variable names; exercise six locale/theme choices and accessible HTML landmarks with self-hosted assets. | [Console presentation][a11y] |
| T077–T078 | Mutating forms need origin and browser-bound CSRF evidence. Exercise middleware at a test route, not by inventing a production endpoint. | [Access](../../../.opencode/skills/tankhor-access/SKILL.md) |
| T079–T084 | Seeded, unseeded and unavailable are distinct readiness states. Assert one probe call and typed refusal rather than manufacturing readiness. | [Ports][ports] |
| T085–T088 | Health 200 and sanitized 503 are both specified; document the schema endpoint finitely through the same OpenAPI router. | [HTTP/UI contract](../contracts/http-ui.md) |
| T089–T092 | Vendored Swagger, disabled external validator and strict CSP are independent of renderer initialization; browser verification came later. | [Console presentation][a11y] |
| T093–T096 | Reject oversized bodies before handler entry; bound concurrency and release permits on completion, error or cancellation. | [HTTP/UI contract](../contracts/http-ui.md) |
| T097–T100 | Export with the runtime schema builder offline, compare generated JSON; export does not prove storage readiness. | [Quality][quality] |
| T101–T104 | Verify the network sandbox itself, then launch the real debug executable on fakes. At this checkpoint the localized shell existed and health was unseeded (503); management was not yet delivered. | [Fixture operation](../../../.opencode/skills/tankhor-browser-fixtures/SKILL.md) |

[ports]: ../../../.opencode/skills/tankhor-ports/SKILL.md
[pg]: ../../../.opencode/skills/tankhor-postgres/SKILL.md
[quality]: ../../../.opencode/skills/tankhor-quality-release/SKILL.md
[a11y]: ../../../.opencode/skills/tankhor-console-a11y/SKILL.md
