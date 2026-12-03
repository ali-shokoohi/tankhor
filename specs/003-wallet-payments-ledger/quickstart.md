# Validate 003 after implementation

Run from the repository root **in an authorized implementation checkout**. This guide names future targets, not tests executed during planning. Use [development setup](../../docs/development.md), the [guarded integration fixture](../001-admin-foundation/contracts/integration-fixtures.md), [port runners](contracts/ports.md) and the [proof map](test-ownership.md). A missing target or refused fixture means no behavior was tested.

## Prepare a private fixture

Use pinned Rust 1.98.1, nextest 0.9.151, SQLx CLI 0.9.0, cargo-deny 0.20.2, `just`, Docker, Node/npm, Python, loopback TLS and browser namespace prerequisites. Do not export production/developer URLs, gateway keys, personal browser data or proxy settings. Use the existing verified operator environment for tests that need it. From a clean test shell:

```sh
unset DATABASE_URL E2E_JOURNEY
just test-tools
cargo nextest run --locked --profile fixture-bootstrap -p testkit
npm ci --prefix e2e
PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers node e2e/node_modules/playwright/cli.js install chromium --only-shell
```

Separate fixture setup from behavior. A nextest integration run leases its own PG16 service; the migration role prepares isolated test databases. All application/observer connections use restricted credentials. Browser projects get a new fake process or a fresh real clone per test and loopback-only providers. Do not weaken the network probe, fixture lease, DB grants or signature checks to obtain a pass.

## Prove each boundary

1. **Value types, properties and contracts.** Run `cargo nextest run --locked -p kernel` and `cargo nextest run --locked -p wallet --all-features`. Drive the shared contract against missing fake behavior, then rerun on the fake; only then drive missing real behavior with the same assertions. Example planned targets:

   ```sh
   cargo nextest run --locked -p testkit --features fakes --test ledger_repository_fake
   cargo nextest run --locked --profile integration -p infra-postgres --test integration_ledger_repository
   cargo nextest run --locked --profile integration -p infra-postgres --test integration_wallet_query
   ```

   Repeat for every [port runner](contracts/ports.md). Run the controlled many-case fake property test and fewer real PG cases against the same independent model. Preserve seeds for counterexamples. Per service save separate mock and shared-state fake REDs before implementation, then the same selectors GREEN and the full affected crate with required features. Do not add a real registrar to 003 to make a test pass.

2. **Verify payment at three boundaries.** Run `cargo nextest run --locked --profile integration -p infra-payment --test integration_payment_gateway_wire` against the synthetic loopback examples in [research](research.md#domestic-payment-adapter). Check explicit IRR/manual verify, stored merchant/Authority/amount and status-only inquiry. At T033–T034 race duplicate service wake-ups with the due worker; exercise all four verify 100/101 × local-credit cases, comparing committed IDs, balanced legs and revision on a third restricted connection. At T035–T036 send actual return GETs separately from the owner-scoped JSON POST; spoofed status or unknown Authority cannot post money. Only at T040–T041 close an actual browser before return and reopen history after the worker turn. Use the registered per-case fixture and independent observer from T037–T038 in both projects. One verified IRR purchase, one +40 and no debit/start. Use a controlled clock; no live or sandbox requests.

3. **Serialize and abort.** Run the actual PG profile, including the planned selections:

   ```sh
   cargo nextest run --locked --profile integration -p infra-postgres -E 'test(pg_fifty_confirms_only_affordable_commit)'
   cargo nextest run --locked --profile integration -p infra-postgres -E 'test(pg_financial_uow_fault_matrix_rolls_back) | test(pg_committed_receipt_survives_repeated_lost_ack)'
   cargo nextest run --locked --profile integration -p infra-postgres
   ```

   Confirm 50 different units costing 15 from 30: exactly 2 receipts, 48 insufficient, no negative balance. Replay a 12-token confirmation after balance fell from 20 to 8: return original receipt. Change quote from 12 to 13, block a 50-token account, fail a write before commit, and drop the acknowledgement after commit in separate cases. Compare original intent, debit, balanced legs, cache, unit/outbox **test** records or absence via another connection; see [fault matrix](test-ownership.md#parallel-postgresql-abort-and-lost-acknowledgement). 005 later repeats with real unit and outbox.

4. **Close the identity handoff.** Fund a real wallet to 120 with committed postings and drive the five [deletion cases](test-ownership.md#deletion-exact-002--003-acceptance-cases-q11-sc-004) through the delivered review/confirm/restore and expiry/settlement paths. Check unavailable and stale revision before allowing confirmation. After fresh day-29 restore compare both account and wallet IDs. At expiry with 40 unresolved, advance the worker repeatedly; independently read erased request and waiting disposition, with zero forfeitures. Resolve success and repeat all deliveries: ordered +40, −160, final zero and one completed receipt. In a fresh failure case: no +40, −120 once and final zero. Verify anonymous finance lookup after restart and absence of restored identity/refund.

5. **Exercise actual screens and finance.** Drive the [browser matrix](test-ownership.md#delivered-screens-pair-each-browser-observation-with-financial-evidence). Compare screen to independently obtained committed records per case, not another rendering of the same result. Preview a price against a read-only transaction and compare journal/order/cache/head before and after; approval alone cannot change the offer. Show unmatched gateway settlement without credit, 50 vs 45 drift with freeze, and separate cash, spend net of returns, liability and forfeiture at a period boundary. Once focused cases pass, run both full projects without a journey filter:

   ```sh
   env -u DATABASE_URL -u E2E_JOURNEY python3 e2e/run-backend.py fake
   env -u DATABASE_URL -u E2E_JOURNEY python3 e2e/run-backend.py real
   ```

## Final checkpoint and evidence

For changed checked SQL, run `just sqlx-prepare`, inspect `.sqlx/`, then `just sqlx-check` (fresh migrated DB/online workspace all-targets/all-features plus locked offline all-targets/all-features). Run `cargo fmt --check`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`, `just test`, `cargo nextest run --locked --profile ci`, full guarded integration, `cargo deny check`, release-feature and context-boundary checks. Compare generated `cargo run --locked -p app -- openapi` to `docs/openapi.json` after reviewed regeneration. Exercise real startup refusal of fakes and database-free fake startup. Enforce **≥90% line coverage per wallet/kernel/identity (and generation when present)** with `cargo llvm-cov nextest`; nightly `cargo mutants -p wallet` with survivor triage. No 85% mutation pass mark.

Record actual command, revision, adapter mode, selected/executed counts, named assertion or compiler failure, exit and committed observer result; distinguish setup, filtered runs, first-pass checks and blocked cases. 003 engineering validates preceding ledger rows while the final row is still open, then the completed trace. Keep the real 005 registrar, live vendor compatibility, physical-device checks, **14 consecutive beta days** with zero drift, Q11 legal and Q24 accounting reviews in their owners' evidence, not the automated pass count.
