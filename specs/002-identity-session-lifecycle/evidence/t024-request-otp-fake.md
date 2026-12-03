# T024 — RequestOtp shared-store driver

Base `059f977421dfe4f858b07c23c675ade2958625be` + Feature 002 worktree; FR-IDN-01–04, AC-IDN-6. Debug, `testkit/fakes` and `identity/mocks`.

`CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test fake_request_user_otp` → exit 101, E0433 (`identity::application` absent), five registered / zero executed. The first attempt also showed E0061 for a missing deterministic ID seed; fixed the test setup and repeated the command.

The driver covers canonical-spelling cooldown with primary/secondary capture, fixed windows including charging both dimensions on denial, retry while primary is paused, retry after lost reservation acknowledgement, and the effect-free abandon/both-fail case. The send service must leave the stored origin available to the later cancellation service. Behavioral execution belongs to T025.
