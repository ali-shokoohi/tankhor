# T029 — Verify OTP and commit the origin

Revision: `059f977421dfe4f858b07c23c675ade2958625be` plus the Feature 002 worktree. Trace: FR-IDN-01–06, FR-IDN-08, SC-03. All PostgreSQL runs used disposable PostgreSQL and restricted runtime roles; the inherited `DATABASE_URL` and `TANKHOR_MIGRATION_DATABASE_URL` were unset.

## Narrow driver chronology

Each command below used `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`.

| Command | Initial exit / registered / executed | First passing run | Observation |
| --- | --- | --- | --- |
| `cargo nextest run --locked -p testkit --features fakes --test mock_verify_user_otp --test fake_verify_user_otp` | 101 / 9 / 0 | 0 / 9 / 9 (`e3a661fd-563c-466b-8942-f06c1af6e7cd`) | Intended E0432 before code. On green, positive ordered mock calls and forbidden calls, two rate scopes, rollback, refusal at exact expiry, committed denial counts and retry of the original operation without reissuing a bearer. |
| `cargo nextest run --locked --profile integration -p infra-postgres --test integration_identity_verify` | 101 / 4 / 0 | 0 / 4 / 4 (`90f0fe72-cb94-4965-9194-a97ca620070d`) | Intended E0432 before code. After fixture setup passed, only one of two contenders could consume one proof. Two independently issued challenges created one account with two distinct sessions. A separate restricted observer verified limits, rollback and retry. |

During the first rerun, a consuming fake fault injector required rebinding the UoW before constructing the service (E0505/E0382, zero bodies). The fault and behavioral assertions were unchanged.

## Shared origin port extension

The resumed disposition now binds the authenticated account, challenge, and original operation. This lets the losing response be reconciled without producing a second session or bearer; authentication, proof consumption and origin disposition are committed together. The binding is checked for matching flow, account and operation and is removed with the origin.

1. `cargo nextest run --locked -p testkit --features fakes --test identity_controls_fake`: added a shared origin contract assertion; initial E0432/E0599 exit 101, 3 registered and zero executed. After fake implementation, exit 0, 3/3 (`a09cf3bd` run prefix).
2. `cargo nextest run --locked --profile integration -p infra-postgres --test integration_identity_contracts`: after fake GREEN and before writing the real extension, E0046 exit 101, 7 registered and zero executed. After migration 0017 and the adapter extension, exit 0, 7/7 (`ec8b8e69` run prefix).

The additional SQL uses bound parameters through SQLx runtime queries; no checked query metadata was modified.

## Final rerun and affected suites

- Same narrow selections: 9/9 (`c7fcaf2b-1855-4b4d-b2e3-b7fea98cddd0`) and 4/4 (`412c04a3-a4b0-442f-b5dd-3cbebe22b1cf`), both exit 0.
- `cargo nextest run --locked -p identity --all-features --status-level fail`: 7/7; `cargo nextest run --locked -p testkit --features fakes --status-level fail`: 235/235, three binaries excluded by the default profile; `cargo nextest run --locked --profile integration -p infra-postgres --status-level fail`: 88/88, one binary excluded by the integration profile. All exited 0 with zero skipped test bodies.
- `just sqlx-check`: exit 0, fresh online metadata check with migrations through 0017, followed by the actual locked offline workspace check. Separate `cargo build --locked --workspace --all-targets --all-features` with `SQLX_OFFLINE=true`: exit 0.
- `cargo fmt --all --check`, `cargo clippy --locked -p identity -p testkit -p infra-postgres --all-targets --all-features -- -D warnings`, `git diff --check`: all exit 0.
