# T066 — VerifyChangeOtp service (mock + fake green, issuance deferred)

**Requirements:** FR-IDN-10 / SC-05 (phone change).
**Driver tasks:** T064 (mock driver), T065 (fake driver).
**HEAD** `059f977421dfe4f858b07c23c675ade2958625be` + worktree.

## Service delivered

`crates/identity/src/application/verify_change_otp.rs` — a `ReadWrite` UoW transaction
mirrors the shape of `verify_otp.rs`: pre-transaction `normalize_phone` + keyed
`lookup_digest`/`phone_rate_key`/`network_rate_key`, then `begin(ReadWrite)` and a single
`verify` helper with commit-on-Ok / rollback-on-Err. The struct field set
`{ uow, otps, rates, clock, crypto, rate, proof_lifetime }` deliberately excludes
`accounts`, `sessions`, `origins` and `ids` — a structural guarantee that no path from
this service can resolve/create an account, restore a deletion, mint a bearer or take an
origin.

Ordering enforced by the mock driver (T064) and observed in the stateful fake (T065):
1. `lock_challenge` before sampling the clock (charge.now set from the locked record's
   expiry budget, matching sign-in verify's pattern).
2. `rates.charge_pair(purpose: Verify)`; `WaitUntil(u)` → `Throttled{u}` (still commits,
   no challenge change).
3. `record.phone == digest` — a mismatched phone yields `InvalidProof` before any crypto
   or consume.
4. **Change-purpose gate before code compare:** only `OldPhone(_)`, `NewPhone(_)` or
   `ReviewedReplacement { .. }` proceed; `SignIn` and `PendingRestore` yield `InvalidProof`
   with zero `verify_otp` / `consume_challenge` / `put_change_proof` calls. This alone
   proves one half of the task ("a sign-in challenge cannot produce a change proof"); the
   inverse half — sign-in `VerifyOtp` refusing a change challenge — is already proven by
   T026–T029 and preserved unchanged.
5. `ProofReadiness::check(...)` with `digest_matches = true`: `Verified` continues;
   `Expired` → `Expired`; `Exhausted` → `Exhausted`; `Used`/`Unbound`/`Superseded`/`Wrong`
   → `InvalidProof`. Change has **no** AlreadyCommitted path — a consumed challenge is
   permanently refused replay.
6. `OtpCode::parse` + `crypto.verify_otp(record.id, &record.binding, &code, record.digest)`.
7. On a mismatch: `otps.record_guess(tx, record.id, record.operation, now)`; then re-read
   `lock_challenge` and if `record.attempts_left == 1 && current.attempts_left == 0`
   return `Exhausted`, else `WrongCode`. Guess commit is still made (both are Ok returns
   from `verify`, so the outer wrapper commits).
8. On a match: `otps.consume_challenge(tx, record.id, input.browser, &record.binding, now)`
   then `otps.put_change_proof(tx, &ChangeProof { id: ChangeProofId::new(*record.digest
   .as_bytes()), binding: record.binding, expires_at: now.checked_add(self.proof_lifetime)
   .filter(|e| *e > now) .ok_or_else(|| DomainError::validation(ErrorCode::InvalidValue))?,
   consumed_at: None })`. The proof's identity is the consumed challenge's keyed
   `OtpDigest` bytes — an unguessable, purpose-separated handle that binds the proof to
   exactly one verified challenge. A new one-time code, generator call or bearer digest
   would violate the "no session/bearer issuance" boundary. Returns
   `Recorded { proof, binding }`.

## Grouped driver gate (T064 + T065)

`CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_verify_change_otp --test fake_verify_change_otp --status-level fail`
exit **0** run `a7793532-f7f0-4ba7-8e47-0e5e5a8dbb71`: 3 mock + 4 fake = **7 / 7 passed,
0 skipped**.

Full affected crates (same offline env): `testkit --features fakes`
run `770859ad-7f11-4233-a093-9c3be7e46a48` **273 / 273 passed, 0 skipped**;
`identity --all-features` run `6315f3fa-741c-477d-bd83-4329a83b4147` **11 / 11 passed**.
`cargo clippy --locked -p identity -p testkit --all-targets --all-features -- -D
warnings`, `cargo fmt --all --check` and `git diff --check` all pass. The two harness
fixes applied after the initial green were lint-only (a catch-all `match` arm removed once
all seven `ProofReadiness` variants were enumerated, an unused `OtpDigest` import
retired, three `usize as u8` truncation lints in the fake driver's enumerated scope
replaced with a single checked `u8::try_from(i).expect(...)`); no assertion or scenario
was weakened.

## What T066 does not claim

- The T065 fake driver's `records_one_bound_proof_without_new_account_or_session`
  verifies the change proof is recorded **without creating another account or session**
  on top of the sign-in bootstrap. It does not drive an actual product phone-change flow.
- **Purpose-aware issuance via `RequestOtp`** (issuing an `OldPhone` / `NewPhone` /
  `ReviewedReplacement`-bound challenge for a change ceremony) is deferred. T064/T065
  seed change challenges directly through the shared `issue_challenge` port so their
  drivers stay focused on the verify-and-persist behaviour. Extending `RequestOtp` with a
  purpose-aware entry point would be undriven production code until its own mock +
  fake driver exists; the constitution (TDD, ports skill) forbids that and overrides the
  literal task-10 wording. T068 (`change_phone` mock+fake driver) and T070/T071
  (reviewed-approval mock+fake driver) own that issuance RED; T069/T072 will make them
  green and reuse the shared `RequestOtp` pipeline (refactoring the private admit/observe
  to accept `browser: BindingDigest, operation: OperationKey` rather than
  `&SendRequest`). This deferral is explicitly recorded, not silently dropped.

## Trace witnesses (added to evidence/traceability.md)

- Task **T064**, witness `verify_change_otp_records_bound_proof_only`, mode **mock**,
  exit 0, selected 3, executed 3, result **green**.
- Task **T065**, witness `records_one_bound_proof_without_new_account_or_session`, mode
  **fake**, exit 0, selected 4, executed 4, result **green**.
These satisfy both the matrix-driver gate keyed at T064 (whose green witness requirement
activates once T066 is checked) and the IDENTITY_SERVICES entry mapping implementation
T066 to drivers T064/T065.
