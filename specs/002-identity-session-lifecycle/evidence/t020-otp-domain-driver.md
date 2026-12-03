# T020 — phone, code and dispatch domain drivers

Revision `059f977421dfe4f858b07c23c675ade2958625be+worktree`. Ran `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p identity --all-features --test otp_domain` after registering the integration target and selecting the already workspace-pinned `proptest` dev dependency.

The first invocation exposed an invalid test-only constant (`OffsetDateTime::MAX`, E0599). The assertion now constructs the maximum UTC value using `PrimitiveDateTime::MAX.assume_utc()` and still checks overflow. The repeated command exited 101 with E0433 for missing `identity::domain` and the resulting unresolved dispatch variants: five authored test bodies, zero executed. T022 must rerun the same selection for behavior evidence.
