# T059 — worker and privacy drivers

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree (FR-IDN-12/15, AC-IDN-4, SC-06/07). All runs used `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`.

| Command | Exit | Registered / executed | First relevant diagnostic or assertion |
| --- | ---: | ---: | --- |
| `cargo nextest run --locked -p worker --test identity_sweep --status-level fail` | 101 | 1 / 0 | E0432 missing `worker::identity_sweep`. |
| `cargo nextest run --locked -p app --features dev-fakes --test identity_worker --status-level fail` | 100 | 1 / 1 | `composed_worker_retries_due_identity_without_rewriting_disposition`: the due request and injected audit failure should reach the composed worker; `run_once` returned success (run `8a175b40-9c3c-4fec-8e19-1bf8dd981f60`). |
| `cargo nextest run --locked -p web --test deletion_http --status-level fail` | 101 | 2 / 0 | E0432 missing `web::identity::privacy`. |

An initial stale lockfile and fixture-only theme import and test macro errors were corrected before the runs above. The drivers cover a bounded page, rollback and retry, shutdown between requests, read-only review, explicit confirm/cancel, stale terms, unavailable balance, and full-page and enhanced rendering. The 120-token number is supplied only by an isolated fixture. The compile-only drivers have no executed assertions yet.
