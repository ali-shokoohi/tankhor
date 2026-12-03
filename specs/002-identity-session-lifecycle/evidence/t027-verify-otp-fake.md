# T027 — VerifyOtp shared-store driver

Revision: `059f977421dfe4f858b07c23c675ade2958625be` plus the implementation worktree through T027. Trace: FR-IDN-01–04, SC-03. Mode: `testkit` `fakes`, controlled time and synthetic SMS capture in one `FakeStore`.

`CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test fake_verify_user_otp` initially found a missing `.await` on test-only signing; corrected before recording the intended RED. Rerun exited 101 with sole E0432: unresolved `identity::application::verify_otp`. Six registered by source, zero discovered by the runner and zero executed.

The driver covers first and returning authentication, individual phone/network send and verify budgets (including charges on refusal), exact expiry and replay, rollback at three intermediate writes, lost-commit acknowledgement reconciled by the original key without returning a bearer, and refusal for pending, blocked or deactivated accounts. T029 owns the behavioral run.
