# T047 — deletion lifecycle domain driver

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree. `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p identity --all-features --test deletion_state --status-level fail` exited 101: after correcting the fixture's clock error constructor, E0432 for the missing `identity::domain::deletion` module was the only diagnostic. Four registered tests, zero executed. No lifecycle behavior claimed before T048.

The driver covers the published window bounds and default, exact accepted deadline, one pending request, changed terms and generation overflow, out-of-order/unavailable time, exact deadline boundaries, and refusal of new personal work for all non-active states. No job port is involved.
