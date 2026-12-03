# T050 — deletion review and confirmation fake-store driver

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree. FR-IDN-12, AC-IDN-4. `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test fake_request_deletion --status-level fail` exited 101 with E0432 for the missing `identity::application::request_deletion`. Four cases registered, zero executed.

The disposable fixture supplies explicitly synthetic disclosure values. It observes both sessions and committed account state after cancellation, unavailable or changed terms and injected proof invalidation failure. It checks one winner for competing confirmations, immutable D after subsequent publication, and original-reviewer retry after lost commit acknowledgement. These are driver obligations; green is deferred to T051.
