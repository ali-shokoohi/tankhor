# T026 — VerifyOtp direct interaction driver

Base `059f977421dfe4f858b07c23c675ade2958625be` + Feature 002 worktree; FR-IDN-01–08, AC-IDN-6. `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_verify_user_otp` → exit 101, E0432: `identity::application::verify_otp` is missing. Three registered, zero executed. Corrected fixture constructor/error names from the first compilation attempt before recording the intended diagnostic.

The ordered mock driver requires challenge locking before clock sampling, paired rate charges, positive proof consumption, typed resolution and session insert, origin take, and a known commit before exposing a bearer. Negative cases cover wrong-guess accounting, foreign flow refusal and unknown commit. Behavior execution belongs to T029.
