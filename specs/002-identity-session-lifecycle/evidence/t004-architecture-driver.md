# T004 — Drive the identity workspace and feature policy

- Revision: `059f977421dfe4f858b07c23c675ade2958625be` plus the T001–T004 worktree.
- Driver: `env CARGO_NET_OFFLINE=true SQLX_OFFLINE=true python3 -m unittest discover -s scripts/tests -p test_architecture.py -v`.
- First execution exited 1: four methods executed, two passed, two failed. The Foundation policy fixture passed. The three identity graph cases accepted pure kernel/admin edges and rejected aliased SQLx and an adapter edge. `test_identity_is_registered_with_a_nondefault_mock_feature` reached its assertion and failed because identity was not a workspace member. `test_identity_mock_feature_is_checked_in_separate_release_closures` reached its assertion and observed an exit 2 from the checker: `unrecognized arguments: --require-identity`. The latter is a missing checker interface, with no identity release closure assertions executed by that command.
- T005 owns the workspace and checker GREEN. No product behavior was executed.
