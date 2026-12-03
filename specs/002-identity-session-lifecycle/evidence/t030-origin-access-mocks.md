# T030 — origin flows and current-account mock drivers

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree. Driver: `crates/testkit/tests/mock_identity_origins.rs` (testkit `fakes`, identity `mocks`). Scope: FR-IDN-05–08; capture, cancel, authorised resume and minimal current-account access.

`CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_identity_origins` exited 101. The first and only compiler error was E0432 for the missing `identity::application::{access, origins}` modules. Four registered, zero executed. This is compile-only RED. The registered assertions cover persist-before-return, typed cancellation, reading the committed resume key and checking destination permission, and absent/stale bearer refusal.
