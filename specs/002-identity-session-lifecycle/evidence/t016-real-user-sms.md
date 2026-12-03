# T016 — real user SMS transports

Revision: `059f977421dfe4f858b07c23c675ade2958625be+worktree`. Witness: both adapters for the identity SmsSender port, FR-IDN-03/04 and AC-IDN-6. The shared contract passed on the fake at T011. All test commands used `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true` and synthetic payloads on separate loopback receivers.

| Command | Exit | Selected / executed | Observation |
| --- | ---: | ---: | --- |
| `cargo nextest run --locked -p infra-sms --test identity_kavenegar --test identity_sms_ir` (before adapters) | 101 | 4 registered / 0 | E0599 missing `new_user`; E0277 missing identity SmsSender impls. Compile-only RED. |
| `cargo nextest run --locked -p infra-sms --test identity_kavenegar --test identity_sms_ir` | 0 | 4 / 4 | Both identical shared contracts plus two redirect/timeout cases passed; run `ea29b487-65d9-4317-819a-159a74009c6e`. |
| `cargo nextest run --locked -p infra-sms --test kavenegar --test sms_ir` | 0 | 4 / 4 | Both Console contracts and redirect/timeout cases passed. |
| `cargo nextest run --locked -p infra-sms --all-features` | 0 | 8 / 8 | Full crate run `a8bde7dd-585c-49c1-abb4-185d93a3504d`; zero skipped. |

The user transports have separate template configuration and refuse to submit Console requests. Each loopback case captured the submitted digits from the Kavenegar form or SMS.ir JSON. Redirect and timeout are ambiguous; there is no retry or adapter-to-adapter dispatch. These tests establish single-submission and classification only. Browser failover and protected account access are T040; carrier delivery requires external evidence. Clippy and `git diff --check` exited 0.
