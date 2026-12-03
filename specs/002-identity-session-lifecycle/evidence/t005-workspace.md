# T005 — Register the identity context

Revision: `059f977421dfe4f858b07c23c675ade2958625be` plus the T001–T005 worktree. Cargo updated the lockfile offline: only the workspace package `identity` and its reference to the already locked `mockall` were added.

| Command | Exit | Execution |
| --- | ---: | --- |
| `env CARGO_NET_OFFLINE=true SQLX_OFFLINE=true python3 -m unittest discover -s scripts/tests -p test_architecture.py -v` | 0 | 4 selected/4 passed. The same driver that failed at T004 finds the member, rejects prohibited edges and confirms separate default and explicit mock closures. |
| `env CARGO_NET_OFFLINE=true SQLX_OFFLINE=true python3 scripts/check-architecture.py` | 0 | Workspace architecture passed. |
| `env CARGO_NET_OFFLINE=true SQLX_OFFLINE=true python3 scripts/check-release-features.py --require-identity` | 0 | Selected identity graphs passed. The negative app release compile reached the intended debug-only `dev-fakes` refusal. |
| `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p identity --all-features --no-tests=pass` | 0 | Empty crate registration only: one test binary, zero selected/executed/skipped. Register and verify each actual target at its driver task. |
| `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest list --locked --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks,identity/mocks --message-format json` | 0 | 396 cases listed; identity binary present, zero bodies executed. |
| `cargo fmt --all --check`; `git diff --check` | 0 | Pass. |

The featured CI and `just test` selectors include `identity/mocks`. There is no identity product service or fake adapter at this task.
