# T009 — shared controls contract drivers

Revision: `059f977421dfe4f858b07c23c675ade2958625be` + worktree through T009.
Trace: `OriginRepository`, `RateLimiter`, `IdentityAuditRepository`.

`CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test identity_controls_fake`

- First invocation, exit 101: the shared runner's async closure borrowed its own disposition parameter (E0373). Corrected fixture ownership; no assertions executed.
- Rerun, exit 101: shared contract code compiled; the fake runner hit intended missing `testkit::fakes::identity` (E0432) and missing `FakeState::identity` (E0609). Three registered tests; zero executed or behaviorally passed. T011 owns their first execution.

The shared suites exercise staged reads and rollback, read-only/foreign handles, competing disposition and audit writes, exact expiry, both throttle scopes charged even on denial, distinct purposes and fixed-window rollover. The audit observer reads committed state outside the transaction.
