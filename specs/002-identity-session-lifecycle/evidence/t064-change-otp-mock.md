# T064 — `verify_change_otp_records_bound_proof_only` (direct mock driver)

**Requirement:** FR-IDN-10 / SC-05 (phone change). **Task:** T064 — write the direct
mockall driver for the change-purpose OTP verification service. This task registers and
runs the driver only; no service behavior is claimed. `crates/identity/src/application/verify_change_otp.rs`
does not exist yet (T066 implements it).

**Named driver file:** `crates/testkit/tests/mock_verify_change_otp.rs`.
**Registration:** added `[[test]] name = "mock_verify_change_otp"` /
`required-features = ["fakes"]` in `crates/testkit/Cargo.toml` after the
`fake_verify_user_otp` block (testkit disables autodiscovery).

## Driver command and result (compile-only RED)

- Command:
  `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_verify_change_otp --status-level fail`
- Revision: `059f977421dfe4f858b07c23c675ade2958625be` + worktree.
- Exit: `101`.
- Sole compiler diagnostic: `E0432: unresolved import identity::application::verify_change_otp`
  (the service module the driver targets).
- Selected: 3 registered test bodies. Executed: **0** (intended compile-only RED —
  zero behavioral assertions ran).

A first harness pass produced an unrelated `E0277: Case: Debug` in the test scaffold; that
was corrected (added `Debug` to the driver's `Case` derive) and the driver was re-run so
the remaining failure is exactly the intended missing-service `E0432`. No behavioral
assertion was reached, so nothing here proves service behavior.

## Service shape the driver fixes (to satisfy at T066)

`VerifyChangeOtp { uow, otps, rates, clock, crypto, rate: RatePolicy, proof_lifetime: Duration }`
deliberately has **no** `accounts`, `sessions`, `origins` or `ids` field, so it cannot
resolve/create an account, restore a deletion, issue a bearer or take an origin.

Ordered effects asserted by the mock driver (one ReadWrite transaction, commit on success,
rollback on refusal):

1. Normalise the phone and derive `lookup_digest`, `phone_rate_key`, `network_rate_key`
   before opening the transaction (mirrors sign-in `VerifyOtp`).
2. `otps.lock_challenge` → `clock.now` → `rates.charge_pair` (purpose `Verify`).
3. Reject a record whose phone digest differs → `InvalidProof`.
4. **Change-purpose gate before the code is compared:** only `OldPhone`/`NewPhone`/
   `ReviewedReplacement` bindings proceed; a `SignIn` (or restore) challenge is refused
   with `InvalidProof` and never produces a change proof. (The inverse — a sign-in
   `VerifyOtp` refusing a change challenge — is already proven by T026–T029.)
5. `ProofReadiness::check`: `Expired`/`Exhausted`/replay(`Used`) → the matching refusal;
   replay is rejected outright (change has no idempotent re-issue path).
6. `crypto.verify_otp` true → `otps.consume_challenge` then
   `otps.put_change_proof(ChangeProof{ id = <consumed challenge digest bytes>, binding =
   the record's binding, expires_at = now + proof_lifetime, consumed_at = None })`; false
   → `otps.record_guess` (wrong code / exhausted), still committed.

The change proof's identity reuses the consumed challenge's keyed `OtpDigest` bytes, so it
binds proof→challenge without a new generator or crypto method and without changing the
architecture gate.

## Cases (registered, not yet executed)

- `verify_change_otp_records_bound_proof_only` — OldPhone, NewPhone and
  ReviewedReplacement each yield `Recorded` with the expected bound proof and expiry, and
  assert the ordered charge/check/consume/persist calls and that `issue_bearer`,
  `digest_bearer`, `protect_phone`, `verify_origin`, `sign_origin` are **never** called.
- `sign_in_challenge_records_no_change_proof` — a `SignIn` challenge returns `InvalidProof`
  with zero `verify_otp`/`consume_challenge`/`put_change_proof`.
- `wrong_code_commits_guess_and_records_no_proof` — a wrong code commits `record_guess` only
  and returns `WrongCode`, with no proof persisted.

These pass at T066, when the service exists; until then the driver is the intended RED.

---

## Addendum 2026-12-02 — overwritten-driver incident and recovery (owner-authorized)

During T068 start, this driver file was mistakenly overwritten by a
reconstruction from notes (the T068 target is `mock_change_phone.rs`; no T068
file existed before this addendum). The reconstruction introduced one mock-setup
defect (`charge_pair` returning `RateDecision::Allowed` where the port returns
`Result<RateDecision, DomainError>`) and did not compile. The original verified
bytes had no git copy (the 002 tree is intentionally uncommitted).

Recovery, per owner instruction: the OpenCode session store retains every tool
input. The original = the recorded T064 `write` content (8,761 bytes,
sha256 `7e75f77052b6a5cd…`) plus its one subsequent `edit` (the
`#[derive(Clone, Copy, Debug)]` fix on `Case`) — no other edit to this path
exists between the original write and the overwrite. These were reassembled and
restored. **This is not claimed to be byte-for-byte identical to the on-disk
file at the T066 gate**, because an earlier in-place `cargo fmt --all` shell
step is not captured as an edit; `rustfmt --edition 2024` was then applied to
this file only (final sha256 `8ba7b6af3d273c4a…`; diff purely cosmetic — import
ordering and line wrapping, no assertion, matcher, sequence or call-count
change). The overwritten reconstruction is preserved at
`/tmp/opencode/mock_verify_change_otp.recreated-overwrite.rs` for inspection.

Behavioral re-verification after restore (all `CARGO_NET_OFFLINE=true
SQLX_OFFLINE=true`, exit 0, zero skipped):

- Grouped gate `cargo nextest run --locked -p testkit --features fakes --test
  mock_verify_change_otp --test fake_verify_change_otp --status-level fail`
  → 7/7 (run `f5675372-7a5c-4163-9d04-5b8c412d81fd`); identical rerun after the
  cosmetic rustfmt pass → 7/7.
- Full featured testkit population, split to exclude the two intentional T067
  compile-RED drivers: registered `[[test]]` targets → 272/272
  (run `e406beaf-d02a-44df-b704-582c11104468`); `--test fixture_ownership` →
  1/1 (run `db36e450-3a38-4110-821f-4273d3dd414b`); `--lib` → 0 cases
  (run `17ee0eea-6fe5-4c85-a49b-867fa9f10699`). Total 273 equals the historical
  T066 full-suite count. An **unfiltered** full `testkit --features fakes` run
  currently stops at build on `mock_identity_settings` /
  `fake_identity_settings` with the recorded intended `E0432`
  (`identity::application::settings` missing until T069); that is the accepted
  mid-TDD state, not a regression.
- `cargo nextest run --locked -p identity --all-features` → 11/11. Scoped
  `cargo clippy --locked -p testkit --features fakes --test mock_verify_change_otp
  --test fake_verify_change_otp -- -D warnings` → clean. `cargo fmt --all --check`
  (after formatting also the two T067 drivers cosmetically),
  `python3 scripts/check-test-traceability.py --feature-dir
  specs/002-identity-session-lifecycle --mode partial` → 0, and
  `git diff --check` → clean.

A passing rerun verifies the tested behavior, not file identity. The three
drivers' named tests, ordered mockall sequences, argument matchers, refusal
cases and forbidden-call `.never()` expectations above remain exactly what the
restored file asserts; no production code was touched by this recovery.
