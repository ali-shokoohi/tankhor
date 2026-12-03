# T006 — Drive the identity port shapes

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus worktree. `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test identity_port_shapes` exited 101: Cargo selected the named test binary for compilation but rustc emitted `E0432` for `identity::ports` and the four missing user ID wrappers. Nine test bodies authored, zero selected at runtime, zero executed. This is the intended compile-only RED, not evidence of service behavior. T007 supplies the interfaces.
