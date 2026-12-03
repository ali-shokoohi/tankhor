# T013 — checked system IDs and coordinated delegation

Revision: `059f977` plus Feature 002 worktree. Port: `IdGenerator`; FR-IDN-01/07/12. Before any T013 implementation, both [T012 selections](t012-real-id-drivers.md) were rerun and returned 101 with the same E0046 diagnostics and zero executed bodies.

System allocations use the existing checked UUIDv7 constructor path with four distinct return types. The settings wrapper delegates to the same underlying sequence and keeps its barrier only in `next_revision_id`. IDs are not bearer credentials.

| Command | Exit | Selected / executed | Observation |
| --- | ---: | ---: | --- |
| `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p infra-system --test id_generator` | 0 | 1 / 1 | `id_generator_contract_real_system`; same shared assertions as T011. Nextest `b5ec7b94-aaad-48e2-a006-26846eabf4bc`. |
| `env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL CARGO_NET_OFFLINE=true SQLX_OFFLINE=true TANKHOR_TEST_OPERATOR_PYTHON=/tmp/opencode/t474-operator.aak6nNzh/venv/bin/python cargo nextest run --locked --profile integration -p infra-postgres --test integration_settings_services -E 'test(=coordinated_ids_delegate_identity_allocations_without_revision_barrier)'` | 0 | 1 / 1 | Shared fixture setup passed. Delegation matches the reference sequence, propagates exhaustion, and does not wait on the revision barrier. Nextest `531ef6f1-317a-49db-ad2c-a9af23afb326`; one unrelated case filtered. |
| `cargo nextest run --locked -p infra-system --all-features` (same offline env) | 0 | 2 / 2 | Full system suite; no skips. |
| `cargo nextest run --locked --profile integration -p infra-postgres --all-features` (same isolated fixture env) | 0 | 77 / 77 | Full integration-profile selection passed; no skipped bodies, one binary excluded by the profile's default filter. |
| `cargo fmt --all --check`; `git diff --check` | 0 | — | Both passed. |
