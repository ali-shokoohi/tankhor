# T014 — real user-purpose crypto and SMS drivers

Revision: `059f977` plus Feature 002 worktree. Evidence rows: IdentityCrypto and identity SmsSender; FR-IDN-03/04 and AC-IDN-6. The shared suites ran successfully on their fakes in [T011](t011-fake-contracts.md) before these runners were written.

All commands used `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`; the three targets were run separately to isolate diagnostics and select the actual registration.

| Command | Exit | Registered / executed | First intended diagnostic |
| --- | ---: | ---: | --- |
| `cargo nextest run --locked -p infra-auth --test identity_crypto` | 101 | 1 / 0 | E0432: no `infra_auth::identity_crypto` module. |
| `cargo nextest run --locked -p infra-sms --test identity_kavenegar` | 101 | 2 / 0 | E0599: missing `KavenegarSender::new_user`; E0277: only the admin sender trait is implemented. |
| `cargo nextest run --locked -p infra-sms --test identity_sms_ir` | 101 | 2 / 0 | E0599: missing `SmsIrSender::new_user`; E0277: only the admin sender trait is implemented. |

These were compile-only REDs; no crypto or provider assertion was executed. Each SMS driver reuses the exact T010 contract and plans a separate loopback receiver for each classification. Capture reconstructs the recipient and digits from the **actual** form or JSON bytes; the fixture supplies only the challenge ID and expiration, which are not provider fields. Dedicated tests exercise refusal to redirect and an ambiguous bounded timeout. No real provider or carrier was contacted.
