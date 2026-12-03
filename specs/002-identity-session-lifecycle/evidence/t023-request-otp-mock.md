# T023 — RequestOtp direct driver

Base revision `059f977421dfe4f858b07c23c675ade2958625be` + Feature 002 worktree; FR-IDN-01, FR-IDN-03/04, AC-IDN-6. Debug, `testkit/fakes` and `identity/mocks`.

`CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_request_user_otp` → exit 101, 3 registered, 0 executed. The initial attempt also exposed test setup issues (sequence import, handle access and category name); corrected them and reran. The remaining intended diagnostics were E0433 (`identity::application` absent) and E0599 (`MockOtpRepository::expect_inspect_send` absent). The operation/cooldown read is needed before charging again or generating a new code; its repository behavior must be shared by both backends.

The driver registers one ordered cross-port matrix covering all primary outcomes and all secondary outcomes for both eligible primary failures, plus exact inter-slot expiry and unknown initial commit. No behavioral assertions ran; T025 owns their execution after both direct and stateful drivers.
