# T065 — `VerifyChangeOtp` shared-store fake driver

**Requirement:** FR-IDN-10 / SC-05 (phone change). **Task:** T065 — drive the same service
(`VerifyChangeOtp`, introduced by T064's mock driver) against one `FakeStore` with the
controlled clock, deterministic IDs, fake crypto and synthetic SMS. This is a
driver-only task; no service behavior is claimed. `crates/identity/src/application/verify_change_otp.rs`
is implemented at T066.

**Named driver file:** `crates/testkit/tests/fake_verify_change_otp.rs`.
**Registration:** `[[test]] name = "fake_verify_change_otp"` /
`required-features = ["fakes"]` in `crates/testkit/Cargo.toml`, after the
`mock_verify_change_otp` block.

## Driver command and result (compile-only RED)

- Command:
  `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test fake_verify_change_otp --status-level fail`
- Revision: `059f977421dfe4f858b07c23c675ade2958625be` + worktree.
- Exit: `101`.
- Sole compiler diagnostic: `E0432: unresolved import identity::application::verify_change_otp`
  (`could not find verify_change_otp in application`) — the service module the driver targets.
  The three imported items (`VerifyChangeOtp`, `ChangeVerifyInput`, `ChangeVerifyResult`)
  come from that one missing module, so every downstream "cannot find type" note is the
  same root cause, not an independent defect.
- Selected: 4 registered test bodies. Executed: **0** (intended compile-only RED).

Earlier iterations surfaced two harness-only issues that were fixed before recording this
RED, so the remaining failure is exactly the intended missing module: an unused
`id_generator::IdGenerator` import (removed), and a `self`/`f` receiver and
`AccountId::parse` vs `.parse::<AccountId>()` scaffolding slip in the fixture. None of
these touched a behavioral assertion.

## What the driver will observe at T066 (stateful fake behavior)

The four bodies assert against committed `store.try_read_committed().identity`:

1. `records_one_bound_proof_without_new_account_or_session` — after a real sign-in
   bootstrap (one account + one live session via `RequestOtp`/`VerifyOtp` and captured
   fake digits), an `OldPhone`, `NewPhone` and `ReviewedReplacement` change challenge each
   verify with the captured code and record exactly one fresh, unused `ChangeProof` whose id
   equals the consumed challenge digest bytes, with the seeded binding and
   `expires_at = now + proof_lifetime`; the consumed challenge is `Consumed`; and the
   account and session counts do not change (the service holds no accounts/sessions field).
2. `sign_in_challenge_yields_no_change_proof` — a `SignIn` challenge is refused
   `InvalidProof`, no proof is persisted and the challenge stays `Pending` (a sign-in
   challenge never yields a change proof; the inverse direction is covered by T026–T029).
3. `wrong_browser_expiry_or_replay_refused` — wrong browser binding, expiry past
   `expires_at`, and a second verify of an already-consumed challenge are each refused with
   no extra proof (exactly one proof after the first success and the rejected replay).
4. `fault_before_proof_rolls_back_consumption` — with `store.fail_identity_write(
   IdentityWrite::ChangeProof)` armed, verification errors, the committed challenge is
   still `Pending` (the consume rolled back) and no proof exists.

These pass at T066; until then the driver is the intended RED and no behavior is credited.
