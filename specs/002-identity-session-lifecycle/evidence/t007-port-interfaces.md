# T007 — Typed identity port interfaces

Revision: `059f977421dfe4f858b07c23c675ade2958625be` + worktree. Driver: T006 (the eight callable port interfaces and four distinct IDs); T019 owns the port matrix verification. `IdGenerator` was left unchanged.

Commands ran with `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`.

| Command | Exit | Selected / executed | Observation |
| --- | --- | --- | --- |
| `cargo nextest run --locked -p testkit --features fakes --test identity_port_shapes` | 101 | 9 declared / 0 | The first rerun resolved the imports; the audit mock returning closure then failed compilation with E0593 (expected 3 arguments). Corrected the driver closure arity; no assertion changed. |
| Same command | 0 | 9 / 9 | All typed port calls and distinct ID assertions passed. |
| `cargo nextest run --locked -p testkit --features fakes` | 0 | 209 / 209 | All selected unit, mock and fake tests passed; fixture-only binaries outside this profile. |
| `cargo nextest run --locked -p kernel --all-features` | 0 | 7 / 7 | Existing kernel suite passed. |
| `cargo nextest run --locked -p identity --all-features --no-tests=pass` | 0 | 0 / 0 | Library test binary built; the crate has no own test bodies at T007. |
| `cargo clippy --locked -p identity --all-targets --all-features -- -D warnings` | 0 | — | Port types and optional mocks lint cleanly. |
| `python3 scripts/check-architecture.py`; `git diff --check` | 0 each | — | Boundary and whitespace checks passed. |
