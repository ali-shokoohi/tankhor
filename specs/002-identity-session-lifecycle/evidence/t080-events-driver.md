# T080 — redacted event driver for committed auth/deletion outcomes (intended executed RED)

**Requirement:** FR-IDN-01–06/12–15 and PRD §13 via [web contract](../contracts/web.md)
("record `auth_prompt_shown` on prompt presentation, `auth_code_sent` only on classified
provider acceptance … no duplicate or success event on rollback; alert on provider
failures"; no phone, code, cookie, origin handle, IP, key, media or payment material).
plan.md §57 fixes the shape: redacted event sink/captured telemetry with injected rollback,
asserting outcomes, origin, provider, new/returning and safe reason; final product event
only on all required evidence.
Driver: `crates/testkit/tests/identity_events.rs` (1 test, registered in
`crates/testkit/Cargo.toml` with `required-features = ["fakes"]`).

## What this task put in place (fixture, not behaviour)

The port did not exist when the driver was written; a compile-and-run RED requires it, so
T080 delivers the full plumbing and the shared contract, and T082 owns the emission
behaviour (the ledger maps driver 80 → implementation 82):

- `identity::ports::AnalyticsRepository` — `record(&self, tx, event_key, occurred_at, event)`
  mirroring the transaction-scoped `IdentityAuditRepository` exactly: a rollback discards
  staged records and a duplicate key for the same committed fact is idempotent (the two
  obligations the driver must be able to prove). `mockall` automock per house style.
- Closed vocabulary (`identity::ports`): `AnalyticsEvent` (8 PRD §13 names),
  `OriginCategory` (the eight bounded rows of the web-contract origin table),
  `AuthFailure` (`rejected|unavailable|unknown`) and the existing `ProviderSlot`.
  `domain/analytics.rs` maps `&Intent → OriginCategory`; the typed enum cannot carry a
  raw selection, item reference, URL or any secret material at all.
- `testkit::fakes::identity::FakeAnalyticsRepository` — per-transaction staged
  `BTreeMap<OperationKey, AnalyticsEvent>` (`IdentityWrite::Analytics` added so the
  one-shot fault injector covers it), idempotent/conflict semantics identical to the
  audit fake.
- Shared contract `analytics_repository_contract` (read-only tx refusal, foreign-tx
  refusal, in-tx dedupe, competing-payload conflict, concurrent winner/loser, rollback
  discards, replay idempotence): green on the fake
  (`analytics_repository_contract_on_fake`, `identity_controls_fake` now 4/4) and on the
  real adapter (`analytics_repository_contract_on_postgres`).
- Real adapter: `infra_postgres::identity::PostgresAnalyticsRepository` over migration
  `0019_identity_analytics.sql` — keyed `INSERT … ON CONFLICT DO NOTHING` plus a payload
  re-read like the audit table, `SELECT, INSERT` granted to `tankhor_fixture_runtime`, and
  a `identity_analytics_shape` CHECK binding each closed event name to exactly its allowed
  bounded columns (the database itself rejects any out-of-vocabulary row).
- Wiring: `IdentityServices.analytics` plus fields on `RequestOtp`, `VerifyOtp`,
  `OriginFlows` and `RequestDeletion`; all constructors updated (real composition, fake
  composition, web test harness, app fixtures, every testkit/infra driver literal — ~30
  mechanical sites). The admin crate's same-named `RequestOtp`/`VerifyOtp` are distinct
  types and were not touched. **No production code emits an event yet**; `worker`'s
  `FinaliseDeletion` deliberately receives no sink (see obligations).

Disclosed interpretations (decisions, not guesses): PRD §13 marks prompt/cancel as
client-surface events, but the 002 server obligation in web.md is "record … on prompt
presentation" / "on explicit cancellation"; the committed server-side facts are
`OriginFlows::capture` (the initiating screen creating its typed reference) and
`OriginFlows::cancel`. The driver therefore pins the events to those two commits.
`auth_code_sent/failed` carry only the provider slot (and bounded reason) because
`SendRequest` has no origin and the PRD key properties say the same; the phone-change
issuance (`execute_change`) shares the dispatch core and its provider dispositions must
record identically.

## RED (intended missing behaviour, executed)

Command: `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test identity_events`
Result: exit 101 — **1 test run: 0 passed, 1 failed**, panic at `identity_events.rs:289`
`assertion left == right failed: prompt belongs to the committed capture — left: 0,
right: 1`. The flow executed first (capture and the Rejected→Accepted failover send
against the scripted fake SMS succeeded); the failure is the absence of application
emission, exactly the behaviour T082 must add. Not a compile-only or setup failure.

The driver pins, in one run: prompt on committed capture (bounded category only);
per-slot classified dispositions (rejected-then-accepted records one `AuthCodeFailed`
*and* one `AuthCodeSent`; an `Unknown` outcome records failure with no secondary dispatch
and no success event); wrong code and refusal record no completion; verification keys
`AuthCompleted` on the verification operation (asserted by key), new vs returning
distinct; idempotent `AlreadyCommitted` replay adds nothing; `AuthCancelled` exactly once
with the refused second cancel silent; deletion confirmations only on the committed
freeze, keyed on the operation with the **actual disclosed balance** (`Tokens(120)`,
second freeze `Tokens(90)`), cancellation and quote-less attempts silent, reconciled
replay not duplicated; restore exactly once with the returning completion; sweep erasure
after the deadline records **no** `AccountDeletedFinal` (identity disposition alone is
not the product-wide completion — T082 must not invent a receipt provider); an injected
`IdentityWrite::InsertSession` rollback leaves the whole committed map unchanged; whole-
run totals 5 prompt / 4 sent / 2 failed / 3 completed / 1 cancelled / 2 requested / 1
restored = 18 events with zero secret material (`PHONE`/`OTHER`/`+98`/`127.0.0.1`/every
delivered OTP absent from all `Debug` renderings).

## Obligations fixed for T082 (all must hold before the green witness rows)

1. Emit inside the deciding transaction via `analytics.record(tx, event_key, now, …)`:
   prompt at `capture` commit, sent/failed at each classified dispatch disposition,
   completed at verification commit keyed on the operation, cancelled at `cancel` commit,
   requested at `confirm` commit keyed on the operation, restored at the committed
   restore; never on replay/refusal paths; never emit `AccountDeletedFinal` in 002.
2. `app/src/telemetry.rs`: relay committed analytics and alert on provider failures
   through the allowlisted diagnostics discipline; wire the relay/role facts so the
   provider-failure alert is observable; no secrets in any emitted line.
3. Observed web templates/locales must render from the same committed facts (prompt
   presentation path), with `check-test-traceability` green witness rows for the
   `auth_and_deletion_events_match_committed_outcomes_without_secrets` name keyed to T080
   recorded when T082 turns this GREEN.

## Gates on this revision (`059f977…+worktree`)

- `cargo nextest run -p identity --all-features` → 11/11.
- `cargo nextest run -p testkit --features fakes --no-fail-fast` (unfiltered) → 308 passed,
  1 failed (the designed red), 0 skipped.
- `cargo nextest run -p web --features admin/mocks` → 108/108.
- `cargo nextest run -p app --features dev-fakes` → 13/13.
- `cargo nextest run --profile integration -p infra-postgres` → 92/92 (incl. both new
  contract tests; migration 0019 applies under the restricted role).
- `cargo nextest run --profile integration -p app --features dev-fakes` → 16/16 (real
  composition boots with the durable analytics adapter).
- `cargo fmt --all --check` clean; workspace `cargo clippy --all-targets --all-features
  -D warnings` clean; `git diff --check` clean;
  `git status --short -- specs/001-admin-foundation/tasks.md
  specs/002-identity-session-lifecycle/checklists/` empty.

No product behaviour changed for end users yet: every existing suite still passes because
nothing emits; the new driver fails because nothing emits. That asymmetry is the task.
