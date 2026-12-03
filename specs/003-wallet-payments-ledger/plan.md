# Implementation Plan: Wallet, payments and token ledger

**Branch:** `main` · **Spec Kit feature selector:** `003-wallet-payments-ledger` · **Date:** 2026-12-03 · **Contract:** [approved 003 spec](spec.md)

## Summary

One wallet per account serves Try It On and Studio. Only a verified IRR payment can credit purchased tokens. Every token movement is an immutable balanced posting; every paid unit is tied to the price and garment the user explicitly confirmed. For the five ways money can move, review the [operation table](contracts/money-operations.md) first. It identifies what a second caller must read when the first caller never got its acknowledgement.

## Technical context

- **Language/platform:** existing Linux Rust workspace, edition 2024, rustc 1.98.1. Modular monolith, path-based surfaces on one domain, background worker. No new distributed transaction coordinator, queue service or payment SDK proposed.
- **Dependencies:** new local crates `wallet`, `infra-payment`; reuse `kernel`, `admin`, `identity`, `infra-postgres`, `infra-auth`, `infra-system`, `web`, `worker`, `testkit`, `app`. Workspace `async-trait`, `thiserror`, `time`, `uuid`, `serde`, `serde_json`, `tokio`, `reqwest`/rustls in gateway adapter only, `sqlx` 0.9.0 in persistence, existing keyed-crypto facilities in `infra-auth`, axum 0.8.9, Askama/askama_web, vendored htmx, Fluent, utoipa/utoipa-axum. Reuse locked dependencies; any new vendor or cryptographic dependency needs explicit review. No circular context imports: keep cross-context data minimal, e.g. a kernel revision/reference, with publication and finance participants composed against ports in `app`.
- **Storage:** PostgreSQL 16; checked SQL, additive migration, separate runtime/migration/preparation roles. Controlled posting, unique economic keys and row-locked balance; immutable versions, request-scoped anonymous settlement, period reporting views. Synthetic external observations stay outside the local transaction.
- **Testing:** proptest, mockall, shared testkit fake and real contracts, guarded Testcontainers/SQLx, wiremock, axum oneshot/scraper/template snapshots, both guarded Playwright projects. No external provider calls. Validate the invariants under 50 overlapping confirmations; no throughput/latency claim from that test. Bound history pages and worker scans, index due work and economic keys; never hold locks across remote calls.
- **Selected domestic gateway:** ZarinPal. [Phase 0](research.md#domestic-payment-adapter) binds the Rust adapter to the documented v4 payment flow and Merchant GraphQL observations. G1 (lost Authority), G2 (negative finality) and G3 (payout allocation/period coverage) restrict the specific actions named there. None blocks the ordinary bound-order verify path.

## Ownership and project structure

The [source inventory](research.md) gives the actual UoW signatures, 001's settings/flags and audit operations, 002's disclosure DTO, privacy delivery, request locking and erasure path. `Tokens` in 002 is not checked shared money; `WalletQuery` is a contract to implement. Prices and finance adjustments are not already supported by the 001 reviewed subject vocabulary.

| Planned source area | Responsibility |
|---|---|
| `crates/kernel/src`, `crates/wallet/src/{domain,application,ports}` | Checked `Tokens`/`Irr`, typed IDs; balanced posting and payment state machines; seven [wallet port contracts](contracts/ports.md) and immutable quotes. |
| `crates/admin`, `crates/identity` | Extend reviewed publication/audit for financial subjects; real deletion review/reconfirm and request-to-wallet handoff before scrub. 002 remains the identity/recovery authority. Implement/extend existing account/settlement repository boundary rather than adding a separate final-delete authority. |
| `crates/infra-postgres/{src,migrations,tests}`, `.sqlx/` | Typed repositories, shared posting transaction, `PgWalletQuery`, settlement and recognized-spend reporting views; SQLx metadata. Restricted-role tests may use a test-only transaction participant in an isolated test schema for unit/outbox observability, never a deployable ersatz generation schema. |
| `crates/infra-payment`, `crates/infra-auth`, `crates/infra-system` | Rust ZarinPal adapter; local quote authentication; reuse clock/typed ID generation. |
| `crates/web`, `crates/worker`, `crates/app`, `e2e/` | Full/partial HTML and versioned JSON, resumable verification and nightly comparison, coherent composition, isolated screen journeys. No SQLx inspection in app dev-dependencies. |
| `crates/testkit/{src,tests}` | One transactional FakeStore, shared contracts, stateful model, fault injection and independent inspection. Test doubles for generation stop at this boundary. |

**Application services and first witnesses.** Each row drives an interaction RED and a separate stateful fake RED before production service code. The [proof map](test-ownership.md) gives observable acceptance criteria; [ports](contracts/ports.md) specifies contract runners, argument matches and refusals.

| Service | Positive interaction and independently committed outcome |
|---|---|
| `StartTopUp` | Bind published offer, intent and origin; commit before gateway initiation. Two identical submissions recover one order; intentional new purchase creates another. |
| `HandleGatewayCallback` | Correlate untrusted browser hint to an already bound Authority; coalesce due verification. Separate owner-scoped JSON trigger uses local replay control. Neither trigger posts money. |
| `VerifyPayment` | Verify outside writer; one matched success commits purchase/credit/cache. Repeat, late correction, wrong amount, and worker race have distinct oracles. |
| `ReconcileUnknown` | Clock-driven bounded scan includes created/no-return and unknown; recheck original order until definitive. No automatic second purchase. |
| `ConfirmDebit` | Lock authority/wallet, resolve replay first, check fresh consent/price/funds for new spend, register on same transaction. Refusal or registrar failure leaves no partial effects. |
| `PostReturn` | Within finalizer's UoW, read actual charged unit and post exact return once with final failure; no effect for a transient retry or disputed success. |
| `AdjustBalance` | Reauthorize approved actor/intent, lock balance, post and audit atomically. Cannot overdraw or reuse approval for another amount. |
| `Forfeit` | Read erased request and all outstanding orders; defer while unknown. When resolved, post actual remainder and complete durable disposition once. |
| `WalletHistory` | Page original orders and linked transactions under owner scope; units/status/refs and no cross-account data or provider cost. |
| `NightlyReconciliation` | Match verified payments to gateway statements and compare cache to postings at a consistent cutoff. Report mismatches; alert/freeze affected wallets; no edit of old entries. |

**Later owners:** 005 supplies real transactional job registration/outbox and terminal outcome; 007/010 prove actual garment/project inputs survive top-up and fresh confirmation; 012 owns any paid Share billing behind its existing OFF decision; 013 consumes the identified finance views and proves dashboards/ops delivery. The [handoff drivers](test-ownership.md#remaining-integration-owners) name the witnesses each owes. Do not enable a production path with a test registrar, and do not count its real-port requirement complete in 003.

## Constitution check

| Gate | Before research | After design |
|---|---|---|
| I, VIII: TDD, traceability | Require named failing behavior before implementation; trace PRD/tech/AC/GR. | [Proof map](test-ownership.md) and [run guide](quickstart.md) specify order, fault points, coverage and per-feature evidence. No recorded pass is inferred from this plan. |
| II, III: context/ports/UoW | No IO in contexts; four deliverables per port; shared transaction and coherent adapter mode. | [Ports](contracts/ports.md) assigns mocks, transactional fakes, shared assertions and real owners; 005's registrar runner is an explicit future gate. Reject production fake wiring and release fake features. |
| IV: money | Enforce L1–L9 in both storage and application paths. | [Model](data-model.md) and [operations](contracts/money-operations.md) specify checked amounts, immutable balanced legs/cache, same-handle job/return, replay/conflict and independent receipts. |
| V, VI: SSR and API | Full-page first, accessible FA/EN, OpenAPI only for versioned JSON. | [Delivery contract](contracts/http.md) and browser matrix pair displayed results with committed facts; no fabricated provider schema. |
| VII, VIII: security, privacy, simplicity | Protect personal/payment data, limit authority, keep release gates distinct. | Role-scoped anonymous settlement, session/CSRF, untrusted return and server verification, bounded reads, protected credentials and receipts, retained links instead of raw payloads. No product decision changed. |

**Result:** pre-design and post-design planning gates satisfied for the specified boundaries; no constitutional exception requested. Implementation and integrated release gates remain open. A missing real adapter cannot be waived by a passing fake or by this planning check.

## Execution order for the eventual task ledger

1. Pin baseline, setup/selection and dependencies separately. Use the linked wire fields and outcomes in research for adapter assertions. For each new or extended port: trait + mock driver; contract RED → shared fake GREEN → same contract RED on missing real behavior → real GREEN. Extend existing ID, audit, review and identity repository contracts along with wallet contracts.
2. Drive pure types, economic identities, balanced postings, price and payment transitions. Then drive service mock and fake tests, including all deliberate refusal/rollback cases. Run real PG concurrency, crash/replay and ledger proof before exposing money-moving delivery. Prove real identity disclosure, restore and anonymous disposition through both worker and web composition. Use [data model](data-model.md) and [test ownership](test-ownership.md) as the acceptance oracle.
3. Drive ZarinPal mapping on wiremock, worker, HTML/JSON, reported aggregates and both browser projects. Preserve scope when a later context is absent; test actual delivered pages, not a made-up paid-start flow. Run [quickstart](quickstart.md) gates.
4. 003 engineering owns the final task trace and guardrail evidence. Generate setup, behavior, remediation if needed, and checkpoint tasks separately with prerequisite, named test, expected observable failure and owner/FR/AC/GR. Validate all preceding boxes **while the final checkbox is open**, then record final trace; record external and 005+ evidence separately. Passing a narrow filtered target is not a full suite or a beta day.

**Planning artifacts:** this plan; [research](research.md); [data model](data-model.md); [ports](contracts/ports.md), [money operations](contracts/money-operations.md), [HTTP](contracts/http.md); [test and ownership map](test-ownership.md); [quickstart](quickstart.md); [task ledger](tasks.md).
