# T071 — `fake_approve_lost_number` (stateful approval driver)

**Requirement:** FR-IDN-10 / SC-05 reviewed support path; CHK023–025 owner clarification.
**Task:** write and run the shared-`FakeStore` approval driver. This is a driver-only task;
no approval service behavior is claimed. The service module
`identity::application::approve_lost_number` lands at T072.

**File:** `crates/testkit/tests/fake_approve_lost_number.rs` (5 `#[tokio::test]` bodies),
registered `[[test]] name = "fake_approve_lost_number"` / `required-features = ["fakes"]`
in `crates/testkit/Cargo.toml` (revision `059f977421dfe4f858b07c23c675ade2958625be` + worktree).

## Driver command and result (compile-only RED)

- Command:
  `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test fake_approve_lost_number --status-level fail`
- Exit `101`; sole root cause `error[E0432]: unresolved import identity::application::approve_lost_number`
  ("could not find `approve_lost_number` in `application`"), once ("due to 1 previous error").
- Selected: 5 registered bodies. Executed: **0** (intended compile-only RED — zero behavioral
  assertions ran).

Two harness defects were corrected so the sole failure is the missing service:
`SecurityEpoch::new` takes `u64` (two `E0308` sites), and `UserChallengeId` must come from
`kernel::ids` rather than the private `identity::ports` re-export. Neither changed an assertion.

## Fixture (real behavior under test, not mocks)

One `FakeStore` + `FixedClock(NOW)` + deterministic ids/crypto/sms; persistence through the
REAL `FakeAccountRepository`/`FakeOtpRepository`; Console authority through the REAL
`FakeSessionStore` + `FakeAdminRepository` on the same store (seeded like Foundation
`fake_approve.rs`: `state.admins` + `state.admin_sessions.insert(*ACTOR, SessionRecord{...})`).
The subject account is created through the ordinary sign-in services; the replacement
claimant proves the NEW number via `RequestOtp::execute_change` with binding
`ReviewedReplacement { case, scope }` (scope: account, CURRENT phone_version fence, the
replacement number's digest, flow) then `VerifyChangeOtp` → one bound proof. Approval id
derives from the proof bytes (one approval per specific fresh proof, ever).

## What each body will observe at T072

1. `approved_action_persists_all_bindings_and_derived_actor_once` — one stored approval with
   every binding (id from proof, case, reason, proof, scope, `expires_at = NOW + lifetime`,
   unconsumed) and `actor` equal to the seeded admin id **derived from the verified Console
   session** (the input has no actor field at all); the account's number and phone_version
   are unchanged (approval ≠ rebind); the proof stays live; a second attempt for the same
   proof stores nothing (fake `insert_unique` single-use).
2. `case_id_or_signed_in_admin_alone_yields_no_approval` — proof + authenticated session with
   the WRONG reviewed-case key → `Refused`, approvals empty, proof unconsumed, identity audit
   empty (case ID/session alone is not approval).
3. `staff_without_completed_second_factor_cannot_approve` (matrix name) — session seeded with
   `factor: None` → mutation-time reauthorisation fails → `Refused`, ZERO approvals, proof
   still live.
4. `fully_authenticated_staff_without_review_creates_no_approval` (matrix name) — complete
   second factor but `reason: None` → `Refused` with ZERO approvals and no account change.
5. `authority_changed_or_rolled_back_approval_leaves_nothing` — (a) admin epoch bumped after
   login: the previously sufficient read-only session is refused at approval time (prior
   access insufficient), ZERO approvals; (b) `fail_identity_write(IdentityWrite::Approval)`
   → `execute` errors and the committed store shows no approval and an unconsumed proof; the
   retry after the transient failure persists exactly one approval.

The fake `put_approval` itself enforces the contract gates the service must satisfy
(active account, live unconsumed proof whose `ReviewedReplacement{case,scope}` matches the
approval, `scope.phone_version == current`, approval no longer-lived than the proof), so a
wrong service wiring cannot silently pass.

## Gates after this task

`python3 scripts/check-test-traceability.py --feature-dir specs/002-identity-session-lifecycle
--mode partial` → exit 0 before and after checking T071 (witness rows for the two matrix
names and the mock/fake service pair are due at implementation gate T072 per
IDENTITY_SERVICES 72 → drivers 70,71). `git diff --check` clean. The 001 ledger and the 25
reviewer-owned 002 checklist boxes are untouched. No SMS, no browser, no wallet evidence is
claimed here; the assisted rebind (and its audit-failure rollback) is driven by T073–T075.
