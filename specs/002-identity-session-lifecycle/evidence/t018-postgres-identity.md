# T018 — PostgreSQL identity persistence

Revision `059f977421dfe4f858b07c23c675ade2958625be+worktree`. With `DATABASE_URL` and `TANKHOR_MIGRATION_DATABASE_URL` unset, export `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true` for the following commands; `just` provides its own disposable migrated database for online preparation and freshness.

| Command | Exit | Observation |
| --- | ---: | --- |
| `cargo nextest run --locked --profile integration -p infra-postgres --test integration_identity_contracts` before implementation | 101 | Expected E0432: `infra_postgres::identity` missing; seven registered, zero executed, no fixture startup. |
| `just sqlx-prepare` after adding the migration and adapters | 0 | Freshly migrated through 0016; reviewed the four new `.sqlx/` entries (advisory lock, account insert, deletion insert, and due scan). No existing query descriptions changed. An earlier attempt applied all migrations but stopped on E0614 in Rust compilation; it earned no metadata or test credit. |
| `just sqlx-check` | 0 | The online `prepare --check` completed on a new database migrated through 0016. The recipe then ran `SQLX_OFFLINE=true cargo check --locked --workspace --all-targets --all-features` successfully. |
| `cargo build --locked --workspace --all-targets --all-features` | 0 | A distinct locked offline build completed, compiling 11 workspace crates. |
| `cargo nextest run --locked --profile integration -p infra-postgres --test integration_identity_contracts` | 0 | `69846d66-99ae-4f9c-8df7-bf0f93a5b296`: 7 selected, 7 executed, all passed. Guarded setup passed. |
| `cargo nextest run --locked --profile integration -p infra-postgres` | 0 | `dc9d2642-7688-473d-9baf-8bc11d0972c5`: 84 selected and executed, all passed; one binary excluded by the integration profile, zero selected cases skipped. |
| `cargo fmt --all --check`, `cargo clippy --locked -p infra-postgres --all-targets --all-features -- -D warnings`, `git diff --check` | 0 | Passed. |

The real run instantiated the six reusable persistence contract suites after their T011 fake passes. Restricted runtime observers independently saw committed writes and verified absence after rollback. The separate schema test exercised runtime DDL, role escalation and audit rewrite refusal; uniqueness of the live phone and operation references; the due scan index; and deadline mutation refusal even for the migration fixture owner. This is the persistence checkpoint; service sequencing and browser lifecycle acceptance have their own drivers.
