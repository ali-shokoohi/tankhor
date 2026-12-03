# T070 — approval-action direct mock driver (US4 reviewed path)

**Requirement:** FR-IDN-10 / SC-05 (reviewed lost-number approval), CHK023–025 owner
clarification. Driver-only task: `identity::application::approve_lost_number` is
implemented at T072 after this driver and the T071 fake driver both exist as REDs.

**File:** `crates/testkit/tests/mock_approve_lost_number.rs`; registered as
`[[test]] name = "mock_approve_lost_number"` / `required-features = ["fakes"]` in
`crates/testkit/Cargo.toml` immediately after the `fake_change_phone` block.

## Command and result (compile-only RED)

- Command:
  `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_approve_lost_number --status-level fail`
- Revision `059f977421dfe4f858b07c23c675ade2958625be` + worktree; exit `101`.
- Sole diagnostic: `E0432 unresolved import identity::application::approve_lost_number`
  ("due to 1 previous error", zero warnings). 3 registered bodies / **0 executed** —
  intended missing-behavior RED, no assertion ran.
- Two harness corrections during RED preparation (neither a behavior change):
  `UserChallengeId` is imported from `kernel::ids` (the ports re-export is private), and
  the unused `UnitOfWork` trait import was removed so the RED carries no warning noise.

## Service shape the driver fixes (T072 implements exactly this)

`ApproveLostNumber { uow, sessions: &dyn admin SessionStore, admins: &dyn admin
AdminRepository, accounts, otps, crypto, clock, approval_lifetime: Duration }` — no
identity session/origin/id ports: approval structurally cannot sign anyone in, rebind, or
create anything beyond the one approval record. `ApprovalInput` carries no `AdminId`:
the actor is derived only from the reauthorised session (posted actors impossible).

Ordered effects asserted: `reason: None` → `Refused` before any transaction; otherwise
begin(ReadWrite) → `clock.now` → `sessions.check_current` → `admins.lock` →
`SessionState::check_access` → `accounts.lock_account` (Active + expected phone version) →
`otps.lock_change_proof` (fresh, unused, binding `ReviewedReplacement{case, scope}`) →
`otps.lock_challenge` (Consumed, same binding, digest bytes == proof id, proved phone ==
scope.phone) → `crypto.lookup_digest(normalize(replacement)) == scope.phone` →
`accounts.put_approval` once with the complete binding — approval id =
`ReviewedApprovalId::new(*proof.as_bytes())` (one approval can ever exist per specific
fresh proof) — then commit → `Approved`.

Key reviewed-path semantics encoded: the scope binds the **replacement** number's digest
(the claimant proved the new number) and the account's current phone version as the
freshness fence; the account's present number is deliberately *not* compared (mock uses
different digests for current vs replacement, and the positive case still commits).

## Bodies (registered, green required at T072)

1. `approve_lost_number_persists_one_bound_single_use_approval` — full ordered sequence;
   `put_approval` matched field-by-field (case, reason, derived actor, proof, scope,
   `expires_at == NOW + 24h`, unconsumed); `rebind_phone`/`consume_approval`/
   `consume_change_proof`/`issue_bearer` forbidden.
2. `staff_without_completed_second_factor_cannot_approve` — (a) mutation-time
   reauthorisation fails (`check_current` → PermissionDenied, modeling the incomplete
   second factor); (b) authority changed after the read-only review (session epoch 0 vs
   locked admin epoch 9 → `check_access` fails). Both: rollback once, zero writes,
   `Approved` never, → `Ok(Refused)`.
3. `fully_authenticated_staff_without_review_creates_no_approval` — valid session but no
   explicit reviewed reason: refusal before `begin` (zero transactions, zero port calls).

`python3 scripts/check-test-traceability.py --feature-dir
specs/002-identity-session-lifecycle --mode partial` exit 0 after this task is checked
(witness rows for both named drivers are due at the T072 implementation gate).
