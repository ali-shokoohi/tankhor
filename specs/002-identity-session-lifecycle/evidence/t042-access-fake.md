# T042 — shared-store access and sign-out driver

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus worktree. FR-IDN-07/08, AC-IDN-3. `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test fake_identity_access --status-level fail` returned 101 after correcting the fixture's account section. E0432 (missing `signout`) and E0599 (missing `authorize_mutation`) were the intended compile-only RED. Three registered; zero bodies executed.

The three cases drive fresh OTP sign-in in two browsers with unchanged first authority, targeted revocation and harmless repeat, rollback on injected write failure, exact expiry, and a competing state change ahead of a protected write. T043 owns the behavior run.
