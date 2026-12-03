# T011 — Identity contracts on the fakes

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree. Scope: T008–T010 port and generator contracts. Run from the repository root with no application database or provider credentials:

```sh
export CARGO_NET_OFFLINE=true SQLX_OFFLINE=true
cargo nextest run --locked -p testkit --features fakes --test identity_records_fake --test identity_controls_fake --test identity_secrets_fake --test id_generator_fake --test identity_port_shapes
cargo nextest run --locked -p testkit --features fakes --status-level fail
cargo nextest run --locked -p kernel --all-features --status-level fail
cargo clippy --locked -p testkit --features fakes --all-targets -- -D warnings
cargo fmt --all --check
git diff --check
```

- **First grouped selection:** exit 101, four E0599 diagnostics for missing extended `IdGenerator` methods in the shared suite, 19 registered bodies and zero executed. The first implementation build then exposed a fake rate limiter name mismatch, corrected without changing the test.
- **Same grouped selection after implementation:** exit 0, 19 executed and passed across five binaries. Nextest run `fc9f8cf0-dfd7-4e99-9ef9-117315404768`. The exact grouped selection with `--status-level fail` reran after lint cleanup (`dd15d766-f731-4528-9e80-ca85a382c614`), also 19/19.
- **Affected suites:** `testkit` 218/218 on `fakes`, with three fixture binaries excluded by the default profile; `kernel` 7/7 on all features. No skipped test bodies in either execution. Clippy, fmt and diff check exited 0 after documentation and formatting corrections; assertions stayed the same.

| Registered runner | Executed witnesses |
| --- | --- |
| `identity_records_fake` | `account_repository_contract_on_fake`, `otp_repository_contract_on_fake`, `identity_session_repository_contract_on_fake` |
| `identity_controls_fake` | `origin_repository_contract_on_fake`, `identity_rate_limiter_contract_on_fake`, `identity_audit_repository_contract_on_fake` |
| `identity_secrets_fake` | `identity_crypto_contract_on_fake`, `identity_sms_sender_contract_on_fake` |
| `id_generator_fake` | `id_generator_fake_passes_contract_and_is_deterministic` (including the four new typed IDs and exhausted source) |
| `identity_port_shapes` | Ten callable-shape tests, including `id_generator_returns_distinct_types_and_propagates_failures` |

The persistence fakes share one serialized working snapshot. The one-shot staged-write fault is configured outside the snapshot and the existing `FakeUnitOfWork` can lose the acknowledgement after committing. The crypto fixture models binding and tamper refusal with process-local synthetic handles; the SMS fixture captures only synthetic inputs in memory. No real adapter, carrier, browser, or product behavior is credited by these runs.
