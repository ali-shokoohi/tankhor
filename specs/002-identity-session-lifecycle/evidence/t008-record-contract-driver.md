# T008 — Shared account, OTP and session contract drivers

Revision `059f977421dfe4f858b07c23c675ade2958625be` + worktree. Trace: the `AccountRepository`, `OtpRepository` and `SessionRepository` rows of `contracts/ports.md`; FR-IDN-02/04/07/08/10/12/14/15. The fake runner selects the same generic suites that T017 will instantiate on PostgreSQL.

`CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test identity_records_fake` exited **101**, 3 registered cases, **0 executed**. The shared testkit library compiled. The runner failed with E0432 (`testkit::fakes::identity` unresolved) and E0609 (`FakeState::identity` absent): the intentionally missing adapter/state, with no fixture or selection failure. No behavioral result is claimed. T011 owns fake GREEN.
