# T028 — Concurrent verification on restricted PostgreSQL

Revision: `059f977421dfe4f858b07c23c675ade2958625be` plus worktree through T028. Trace: FR-IDN-01–04, SC-03. Mode: integration profile with separate restricted PostgreSQL service connections and a third committed-state observer; synthetic SMS and controllable time.

`env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked --profile integration -p infra-postgres --test integration_identity_verify` exited 101 with E0432 (missing `identity::application::verify_otp`). Four source-registered cases; 0 discovered, 0 executed, no integration setup ran. This is the intended compile-only RED for T029.

The cases separately require one winner against one challenge; two valid challenges producing two sessions on the same new account; charged phone/network scopes under contention even on refusal; and atomic rollback when the origin cannot be taken, followed by a retry.
