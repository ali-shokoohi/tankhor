# T037 — identity composition

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree. FR-IDN-03/04/07. Before implementation, the T036 selector ran three tests, with one pass and two executed failures at `GET /sign-in` (404; run `07c10a75-0dad-4990-b80a-e7a7fa10e1ea`, exit 100). No fixture setup failure accounted for those assertions.

Environment: `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`, inherited DB and migration URLs unset, guarded PostgreSQL integration fixture with the test-only operator interpreter. Commands, each exit 0:

| Command | Observed |
| --- | --- |
| `cargo nextest run --locked --profile integration -p app --features dev-fakes --test integration_identity_composition --status-level fail` | 3/3, `cb8a79fe-bea9-406f-87d0-6bbe763046a0` |
| `cargo nextest run --locked -p app --features dev-fakes --status-level fail` | 12/12, `0adcc9e0-9092-4044-812a-41e36299a794`, eight profile-excluded binaries |
| `cargo nextest run --locked --profile integration -p app --features dev-fakes --status-level fail` | 14/14, `8beee0aa-7e47-4e64-9370-deca409ed886`, eight profile-excluded binaries |
| `cargo clippy --locked -q -p app --all-targets --all-features -- -D warnings`; `python3 scripts/check-architecture.py`; `python3 scripts/check-release-features.py --require-identity`; `cargo fmt --all --check`; `git diff --check` | All passed |

The initial full default run found three existing listener scenarios missing the new required config. Their original assertions now pass with the common, synthetic identity fixture config. An additional no-default-features Clippy probe reported pre-existing missing `# Errors` documentation on fake registry and worker feature-off functions; that probe does not substitute for the passing all-features lint and release feature check.

Both modes mount the same user routes. The real mode uses a separately keyed crypto adapter and distinct user SMS templates. The driver observes the configured templates on loopback and refuses invalid startup settings or production fake selection. Browser verification with the secondary payload is still T040.
