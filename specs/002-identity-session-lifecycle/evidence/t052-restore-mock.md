# T052 — recovery interaction driver

FR-IDN-14 / AC-IDN-5. Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree. `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_restore --status-level fail` exited 100, 2 selected/2 executed, 0 passed, 0 skipped, run `b4dc2ca7-972b-422d-9c43-4c750263b5e9`.

Both bodies reached `VerifyOtp` and observed `MockClock::now(): Method sequence violation`: verification sampled time without locking the current phone subject and frozen request for a pending-lifecycle challenge. The positive driver requires those locks before time, one challenge consumption, restoring the same account, one new session at the current generation, persisted origin and known commit. The boundary driver requires no verification success, proof consumption or session at D. GREEN belongs to T054.
