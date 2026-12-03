# T017 — Restricted PostgreSQL contract drivers

At `059f977` + Feature 002 worktree, after the six shared persistence suites passed on the fakes at T011, registered them in `integration_identity_contracts` against the proposed PostgreSQL repositories. A seventh case drives grants, migration-level uniqueness, immutable deadline, due indexing, and observation of committed and rolled-back writes from a separate runtime pool. Each case uses a separate canonical-migrator database. Only the blocked/deactivated fixture transition and the deadline trigger check use the fixture owner.

```sh
env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL CARGO_NET_OFFLINE=true SQLX_OFFLINE=true \
  cargo nextest run --locked --profile integration -p infra-postgres --test integration_identity_contracts
```

Initial compilation exposed SQLx 0.9's `SqlSafeStr` type check on the test count queries; replaced the two fixed table queries with literal statements and reran the same command. Exit 101: intended `E0432`, unresolved import `infra_postgres::identity`. Seven registered cases, zero executed, no integration setup or runtime behavior observed. T018 owns the implementation and rerun.
