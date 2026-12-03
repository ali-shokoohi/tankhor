# T019 — foundational port checkpoint

Revision `059f977421dfe4f858b07c23c675ade2958625be+worktree`. All commands ran from the repository root with `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true` and without external database URLs.

| Shared contract | Fake runner | Real runner | Details |
| --- | --- | --- | --- |
| `account_repository_contract` | `identity_records_fake` | `integration_identity_contracts` | Unique phone, lifecycle, immutable deadline, request-scoped scrub. |
| `otp_repository_contract` | `identity_records_fake` | `integration_identity_contracts` | Dispatch/attempts, exact expiry and scoped one-use proof/approval. |
| `identity_session_repository_contract` | `identity_records_fake` | `integration_identity_contracts` | Independent digests, expiry/generation and revocation. |
| `origin_repository_contract` | `identity_controls_fake` | `integration_identity_contracts` | One disposition and stable action key. |
| `identity_rate_limiter_contract` | `identity_controls_fake` | `integration_identity_contracts` | Both scopes charged even when denied. |
| `identity_audit_repository_contract` | `identity_controls_fake` | `integration_identity_contracts` | Idempotent append; conflicting payload refused. |
| `identity_crypto_contract` | `identity_secrets_fake` | `infra-auth::identity_crypto` | Code, purpose, redaction and tamper checks. |
| `identity_sms_sender_contract` | `identity_secrets_fake` | `infra-sms::identity_kavenegar` and `infra-sms::identity_sms_ir` | Separate loopback payloads and submission outcome classifications. |
| `id_generator_contract` | `testkit::id_generator_fake` | `infra-system::id_generator` | Extended IDs and typed exhaustion; PG wrapper delegation also passed. |
| `clock_contract` | `testkit::clock_fake` | `infra-system::clock` | Unchanged FixedClock and SystemClock. |
| `unit_of_work_contract` | `testkit::unit_of_work_fake` | `infra-postgres::integration_unit_of_work` | Unchanged fake and PostgreSQL UoW. |
| `settings_repository_contract` | `testkit::settings_repository_fake` | `infra-postgres::integration_settings_repository` | Unchanged FakeSettingsRepository and real published registry. |

The [execution index](traceability.md) links each executing runner. The new fake group ran 19/19 before real adapter work. The PostgreSQL narrow group ran 7/7, including runtime grants and separate restricted committed-state observers after success and rollback; the full PostgreSQL integration crate suite ran 84/84. See [T018](t018-postgres-identity.md) for the freshness and build gates.

| T019 command | Exit | Selected / executed | Result |
| --- | ---: | --- | --- |
| `cargo nextest run --locked -p testkit --features fakes --test clock_fake --test unit_of_work_fake --test settings_repository_fake` | 0 | 3 / 3 | Passed on first execution, run `6c8e4745-3893-46c0-b052-6408ef05ec4e`. |
| `cargo nextest run --locked -p infra-system --test clock` | 0 | 1 / 1 | Passed on first execution, run `8a0f875b-3d9c-4a14-a88e-183cd8d0bc80`. |
| `cargo nextest run --locked --profile integration -p infra-postgres --test integration_unit_of_work --test integration_settings_repository` | 0 | 2 / 2 | Passed on first execution, run `caed75f1-0000-44d4-a4c4-ee6ea1691e69`; guarded setup passed. |
| `cargo nextest list --locked -p testkit --features fakes,identity/mocks -E 'binary(identity_port_shapes)' --message-format json` | 0 | 10 discovered / 0 | Callable mocks and typed ID driver discovered; discovery only. |
