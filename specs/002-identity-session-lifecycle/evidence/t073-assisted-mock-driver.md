# T073 — `mock_assisted_change.rs` (assisted rebind direct-mock driver)

**Requirement:** FR-IDN-10 / SC-05 (reviewed support path). Driver-only task: the assisted
entry points `AssistedChange` / `AssistedInput` are implemented inside the existing
`crates/identity/src/application/change_phone.rs` module at T076 (per the ledger), so this
driver compiles against the ordinary rebind items that already exist and the single missing
import is the intended behavior gap.

**Command:** `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_assisted_change --status-level fail`
**Revision:** `059f977421dfe4f858b07c23c675ade2958625be` + worktree.
**Result:** exit 101; sole diagnostic `error[E0432]: unresolved imports identity::application::change_phone::AssistedChange, AssistedInput` ("due to 1 previous error"). Compile-only intended RED: 7 registered bodies, 0 executed. A first pass also showed an `E0507` mockall harness defect (`record` moved out of an `FnMut` closure); fixed harness-side with `record.clone()` and re-ran, leaving E0432 alone.

## Service shape the driver fixes (implemented at T076)

`AssistedChange { uow, accounts, otps, crypto, audit, clock }` — deliberately no admin
SessionStore (authorisation for the rebind IS the stored single-use approval; the staff
session was reauthorised at the approval action T070/T072, and the approval is what carries
the actor attribution), no identity SessionRepository/origins/ids (structurally cannot sign
the claimant in), and `AssistedInput { approval: ReviewedApprovalId, proof: ChangeProofId,
proof_challenge: UserChallengeId, expected_phone_version: u64, replacement: &str }`.
Reuses `ChangeOutcome { Changed{account}, InvalidProof, Conflict }`.

Ordered effects (one transaction; commit only after the attributed event):
1. begin ReadWrite → 2. `accounts.lock_approval` (None → InvalidProof) → 3. `clock.now` →
approval `consumed_at`/`now < expires_at` gate → 4. `accounts.lock_account(scope.account)`
(None/not-Active → InvalidProof) → 5. stale fence: `expected_phone_version !=
account.phone_version` → Conflict → 6. `otps.lock_change_proof` — must be fresh, unused and
bound `OtpBinding::ReviewedReplacement { case: approval.case, scope: approval.scope }`
(wrong purpose/case/expired → InvalidProof) → 7. `otps.lock_challenge(proof_challenge)` —
Consumed, binding equals the proof's, `ChangeProofId::new(*digest.as_bytes()) == proof`,
`phone == scope.phone` → 8. service digests `normalize_phone(replacement)` and requires
`lookup_digest == scope.phone` (the rebind can only write the number the proof actually
verified) → 9. competing `accounts.lock_phone(digest)` — any holder → Conflict, proofs and
approval remain untouched → 10. `crypto.protect_phone(account, &number)` → 11.
`consume_approval` → 12. `consume_change_proof` → 13. `rebind_phone(same account,
expected version, PhoneRecord{digest, encrypted})` → 14. `audit.append(OperationKey::new(
*approval.as_bytes()), IdentityAuditEvent::AssistedPhoneChange { actor: approval.actor,
case, reason, occurred_at })` — attributed to the stored approving actor, digest-level
payload only → 15. commit.

## Bodies (7 registered, 0 executed at this RED)

- `assisted_rebind_consumes_both_spends_and_appends_attributed_audit` — full ordered happy
sequence incl. exact `withf` on the event key/payload and commit-then-Changed.
- `assisted_missing_or_spent_or_expired_approval_refuses` — three cases, InvalidProof, zero
spends/rebind/event, rollback once.
- `assisted_stale_expected_version_conflicts_without_spends` — Conflict before any proof is
consulted.
- `assisted_wrong_purpose_case_or_expired_proof_refuses` — three proof-gate cases.
- `assisted_challenge_tie_failures_refuse` — missing challenge; challenge that proved a
different number.
- `assisted_number_in_use_conflicts_without_consuming` — lock_phone returns another account's
record; approval/proof stay unconsumed, no event, rollback.
- `audit_failure_rolls_back_rebind_and_both_consumptions` — both consumes + rebind run, the
attributed append fails, so commit never happens and rollback releases everything (the
observable "original number and both one-use records unchanged" is proven statefully at
T074/T075).

No approval is consumed here beyond the happy-path assertions; mockall FIFO expectation
semantics keep the never() checks precise. No production code changed by this task.
