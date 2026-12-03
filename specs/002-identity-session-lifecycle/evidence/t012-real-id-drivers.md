# T012 — real ID and PostgreSQL test-wrapper drivers

Revision: `059f977` plus Feature 002 worktree. Trace: `IdGenerator` port, FR-IDN-01/07/12; T011 fake contract GREEN precedes these selections.

| Command | Mode | Exit | Registered / executed | First relevant diagnostic |
| --- | --- | ---: | ---: | --- |
| `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p infra-system --test id_generator` | Real system adapter, locked offline | 101 | 1 / 0 | E0046 at `SystemIdGenerator`: missing `next_account_id`, `next_user_session_id`, `next_user_challenge_id`, `next_deletion_request_id`. |
| `env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL CARGO_NET_OFFLINE=true SQLX_OFFLINE=true TANKHOR_TEST_OPERATOR_PYTHON=/tmp/opencode/t474-operator.aak6nNzh/venv/bin/python cargo nextest run --locked --profile integration -p infra-postgres --test integration_settings_services -E 'test(=coordinated_ids_delegate_identity_allocations_without_revision_barrier)'` | PostgreSQL integration profile, locked offline compilation | 101 | 1 / 0 | E0046 at `CoordinatedIds`: missing the same four methods. Shared fixture setup was not reached. |

Both are intended compile-only REDs. The real runner invokes the unchanged extended `id_generator_contract` from T010. The coordination driver compares the four typed allocations to an independent sequence with the same seed, checks exhaustion propagation, and uses a barrier without a second participant to detect accidental waits. The first wrapper selection used `settings::` in its name; the registration was moved to the owning integration binary to avoid duplicating it across modules importing the shared settings support file. The recorded selection reran with the same E0046.
