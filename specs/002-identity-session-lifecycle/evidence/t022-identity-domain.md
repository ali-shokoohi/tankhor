# T022 — phone, OTP and origin policy

Revision `059f977421dfe4f858b07c23c675ade2958625be+worktree`. Commands ran with `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`.

| Narrow command | Before implementation | Final result |
| --- | --- | --- |
| `cargo nextest run --locked -p identity --all-features --test otp_domain` | Exit 101, E0433 missing domain, 5 registered / 0 executed. | Exit 0, 5/5, run `4bb1293d-ff6d-4ba2-b87a-175f95c656cf`. |
| `cargo nextest run --locked -p identity --all-features --test origin_context` | Exit 101, E0433 missing domain, 2 registered / 0 executed. | Exit 0, 2/2, run `5c72c2c6-d5b6-42fd-8087-5360a5112344`. |

After adding the domain, the first OTP compilation exposed E0716 in the proptest macro; retaining the normalized value in a local binding fixed the test harness without changing the assertion. The full `cargo nextest run --locked -p identity --all-features` passed 7/7 (run `c4601f5a-ee3f-4e3b-8f17-0c996af93837`). Identity clippy for all targets/features, workspace formatting and `git diff --check` passed.

The policy uses injected time and supplied limits. The origin stores closed, separately encoded action and prior selection variants; a sanitized claim is required for binding checks. These are pure domain tests. They do not send SMS, resume an action, or execute any browser or consumer behavior.
