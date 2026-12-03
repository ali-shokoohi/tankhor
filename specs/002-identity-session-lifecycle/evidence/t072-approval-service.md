# T072 — reviewed approval service (`approve_lost_number`)

**Requirement:** FR-IDN-10 / SC-05 (reviewed support path), CHK023–025 owner clarification.
Implements the T070 direct-mock and T071 stateful-fake drivers in
`crates/identity/src/application/approve_lost_number.rs` (exported `pub mod
approve_lost_number;` in `application/mod.rs`).

## Delivered shape (fixed by the two drivers)

`ApproveLostNumber { uow, sessions: admin::ports::SessionStore, admins:
admin::ports::AdminRepository, accounts, otps, crypto, clock, approval_lifetime }`. There is
no identity session, origin or id-generator port on this struct: approval structurally
cannot sign anyone in, issue a bearer, take an origin or rebind. `ApprovalInput` carries no
`AdminId` field: the actor is **derived** from the verified Console session, never posted.

Ordered effects inside one ReadWrite transaction: `clock.now` →
`sessions.check_current` (mutation-time reauthorisation; incomplete second factor, expiry,
idle timeout, revoked session or epoch change → refusal) → `admins.lock` +
`session.check_access` (eligibility re-read; prior read-only access is insufficient if
authority changed before approval) → `accounts.lock_account` (Active and phone version at
the reviewed expectation) → `otps.lock_change_proof` (fresh, unused, binding
`ReviewedReplacement{case, scope}` with case matching input and scope bound to this account
and current phone version) → `otps.lock_challenge` (Consumed, identical binding, its digest
bytes **are** the proof id, proved number equals `scope.phone`) →
`crypto.lookup_digest(normalize(replacement)) == scope.phone` →
`accounts.put_approval` → commit. The approval id is
`ReviewedApprovalId::new(*proof.as_bytes())`: exactly one approval can ever exist for a
specific fresh proof; a second attempt conflicts. `reason: None` refuses **before** begin —
zero transactions, zero port calls. Authority/eligibility/ownership/proof failures return
`Refused` with rollback and no approval write; dependency errors propagate after rollback.

## Evidence

- RED predecessors: T070 mock driver (sole E0432 missing module, 3 registered/0 executed,
  [t070-approval-mock-driver.md](t070-approval-mock-driver.md)) and T071 fake driver (sole
  E0432, 5 registered/0 executed, [t071-approval-fake-driver.md](t071-approval-fake-driver.md)).
- GREEN, first executable run (no behavior iteration): grouped
  `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_approve_lost_number --test fake_approve_lost_number --status-level fail`
  → **8/8 passed, 0 skipped** (3 mock + 5 fake).
- `cargo nextest run --locked -p identity --all-features --status-level fail` → 11/11.
- Full unfiltered `cargo nextest run --locked -p testkit --features fakes` → **296/296, 0
  skipped** (288 previous + 8 approval; every binary compiles and executed).
- `cargo clippy --locked -p identity -p testkit --all-targets --all-features -- -D warnings`
  → No issues found; `cargo fmt --all --check` OK; `git diff --check` OK.
  Harness-lint iterations (doc backticks, unused-self/elided-lifetime/too-many-arguments
  refactorings of the two drivers' `input` builders) changed zero assertions; production-side
  fixes were the `let-else` rewrites plus removal of an accidental dead helper.

Five GREEN witness rows (three keyed T070, two keyed T071 — including both matrix names
`staff_without_completed_second_factor_cannot_approve` and
`fully_authenticated_staff_without_review_creates_no_approval` in each mode) are in
[traceability.md](traceability.md). `python3 scripts/check-test-traceability.py
--feature-dir specs/002-identity-session-lifecycle --mode partial` ran exit 0 before the
checkbox and after it.

## Boundaries

Approval ≠ rebind: this task changes no number and creates no session. The assisted rebind
and its audit-failure rollback are T073–T076. No checked SQL or adapter changed (fake
`put_approval` validation already enforced the contract per T011/T017); no `sqlx-prepare`
obligation this task.
