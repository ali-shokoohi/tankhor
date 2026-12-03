# T041 — direct access and sign-out driver

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus worktree. FR-IDN-07/08, AC-IDN-3. `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_identity_access --status-level fail` returned 101: after correcting the fixture bearer constructor, the sole diagnostic was E0432 (missing `identity::application::signout`). Three registered; zero test bodies executed.

The driver expects the presented bearer digest, current session and account checks, and after-lock time. On success it expects exactly one targeted revocation and a known commit; stale authority rolls back without revocation. Account-wide invalidation and generation changes have no expectations and would fail the driver. Behavioral verification is due in T043.
