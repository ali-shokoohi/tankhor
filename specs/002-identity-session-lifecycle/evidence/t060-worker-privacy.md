# T060 — identity sweep and protected privacy review

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree (FR-IDN-12/15, AC-IDN-4, SC-06/07). Before editing, all three [T059 commands](t059-worker-privacy-drivers.md) reproduced their intended results: worker and web compile-only REDs (E0432, 1 and 2 registered, zero executed); app executed RED (1/1, injected failure never reached the worker, `141c5dfd-ba39-4e88-a3d5-71c745d6e9b5`).

The worker processes bounded batches and stops between requests. Audit failure rolls back scrub, and a subsequent run retries it without rewriting a completed disposition. The protected privacy form rechecks current authority and renders unavailable with retry and no confirm button when the server lacks a balance source. The isolated fixture tests disclosure, cancellation, stale terms and an explicit confirmation while using a typed 120-token amount supplied within the fixture. It does not supply production balance or prove financial settlement. The first HTTP reruns caught invalid catalog metadata and the fixture's mismatch between its English assertions and the default stored Persian locale; fixed the metadata and set the fixture account to English without weakening any assertion.

All runs below used `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`:

| Command | Exit | Executed / passed, skipped | Run ID |
| --- | ---: | --- | --- |
| `cargo nextest run --locked -p worker --test identity_sweep --status-level fail` | 0 | 1/1, 0 | `8c537a3d-1d64-4ff8-9c9f-6e007e8f7f32` |
| `cargo nextest run --locked -p app --features dev-fakes --test identity_worker --status-level fail` | 0 | 1/1, 0 | `2d3ab663-37ff-4cfe-8532-0c8d72c3c182` |
| `cargo nextest run --locked -p web --test deletion_http --status-level fail` | 0 | 2/2, 0 | `bd3c0fa3-38e0-4ead-b3fc-4ef23d0d85ea` |

Full suites (all exit 0, zero skipped test bodies): `cargo nextest run --locked -p worker --status-level fail` 4/4; `-p web --features admin/mocks --status-level fail` 104/104; `-p app --features dev-fakes --status-level fail` 13/13 (eight profile-excluded binaries); `--profile integration -p app --features dev-fakes --status-level fail` 14/14 (nine profile-excluded binaries, guarded fixture setup succeeded). Integration used the private operator Python and unset inherited DB URLs. `cargo clippy --locked -p worker -p app -p web --all-targets --all-features -- -D warnings`, `cargo fmt --all --check` and `git diff --check` exited 0 after test-only lint fixes. The rendered browser refusal remains an independent T063 witness for each served mode.
