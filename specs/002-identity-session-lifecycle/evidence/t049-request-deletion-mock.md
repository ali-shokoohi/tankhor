# T049 — deletion review and confirmation mock driver

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree. FR-IDN-12, AC-IDN-4. `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_request_deletion --status-level fail` exited 101 with E0432 for the missing `identity::application::request_deletion` module after correcting the mock ID method and fixture preferences. Three cases were registered; zero assertions ran.

The driver expects an authenticated reviewer, the published recovery setting, an isolated typed disclosure, and the exact displayed deadline. Confirmation must lock before sampling the clock and commit the frozen request plus all session and proof invalidation in one transaction. Cancel, unavailable disclosure, changed decision/version, expired terms and a different session cannot write. Green is deferred to T051.
