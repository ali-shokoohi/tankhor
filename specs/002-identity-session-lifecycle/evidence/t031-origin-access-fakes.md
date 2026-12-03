# T031 — origin flows and current account on one FakeStore

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree. FR-IDN-05–08. Driver: `crates/testkit/tests/fake_identity_origins.rs` (testkit `fakes`).

`CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test fake_identity_origins` exited 101 (E0432; `identity::application::{access, origins}` absent). Four registered, zero executed. The shared-store tests drive competing verification/cancellation, a committed response retry with one consumer save key, wrong flow/tamper/exact expiry, and review/consent without effects. Current-account checks before and after targeted session revocation use the original bearer.
