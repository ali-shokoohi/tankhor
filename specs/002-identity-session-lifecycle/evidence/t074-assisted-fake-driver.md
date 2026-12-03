# T074 — assisted rebind on the shared stateful fake (driver only)

**Requirement:** FR-IDN-10 / SC-05 (reviewed support path). **Task:** T074 — drive
`AssistedChange` behavior on one `FakeStore` before the implementation (T076). This task
registers and runs the driver only; no assisted-rebind behavior is claimed.

**Named driver file:** `crates/testkit/tests/fake_assisted_change.rs`.
**Registration:** `[[test]] name = "fake_assisted_change"` /
`required-features = ["fakes"]` in `crates/testkit/Cargo.toml` immediately after the
`mock_assisted_change` block.

## Command and result (compile-only red)

- Command:
  `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test fake_assisted_change --status-level fail`
- Revision: `059f977421dfe4f858b07c23c675ade2958625be` + worktree.
- Exit: 101.
- Sole diagnostic: `E0432: unresolved imports identity::application::change_phone::AssistedChange, identity::application::change_phone::AssistedInput` ("due to 1 previous error", zero warnings after two harness-only cleanups: removed an unused trait import, and gave sub-case (a) an existence assertion so every bound value is used). No test body executed — the module exists but the assisted entry points arrive at T076, so this is the intended missing-behavior compile red, not a setup failure.
- Registered bodies: 4; executed: 0.

## Fixture (real services, one store)

Console authority is seeded once through the delivered Foundation fakes
(`FakeAdminRepository`/`FakeSessionStore` over the same `FakeStore`, second-factor-complete
session under a fixed digest). For each case the target account is created by the real
sign-in chain (`put_origin` → `RequestOtp::execute` → captured fake-SMS digits →
`VerifyOtp`), the replacement-number proof by the real reviewed-purpose issuance
(`RequestOtp::execute_change` with `OtpBinding::ReviewedReplacement { case, scope }` →
`VerifyChangeOtp`), and the approval by the real `ApproveLostNumber` service. The driver
then calls only `AssistedChange`. Persistence observability comes from
`committed().identity` (`approvals`, `proofs`, `audit`, `accounts`, `sessions`), and audit
failure injection uses the existing one-shot `fail_identity_write(IdentityWrite::Audit)`.

## What each body will observe at T076

1. `assisted_inputs_vary_independently_and_refuse_unchanged` — each input varied alone
   against an otherwise-valid state: (a) a bogus approval id refuses even while a genuine
   approval sits unspent on record; (b) a **different fresh proof for the same number**
   refuses because the approval binds its specific proof; (c) a stale
   `expected_phone_version` conflicts before any spend; (d) typing a number other than the
   reviewed replacement refuses on the digest fence. Every sub-case re-observes: original
   phone digest and version, approval unspent, proof live, `audit` empty.
2. `assisted_reuse_spends_once_and_emits_one_attributed_event` — success moves exactly one
   `phone_version` on the same account id (generation/preferences unchanged), leaves the
   session set identical (no sign-in, creation or merge), and stores exactly one event under
   key `OperationKey::new(*approval.as_bytes())` with payload
   `AssistedPhoneChange { actor: <approving admin derived from the stored approval — the
   input carries no actor field>, case, reason: RecycledNumber, occurred_at }`. Reuse of the
   spent approval then refuses with no second event and no further version movement.
3. `assisted_conflicting_number_changes_nothing` — with a second live account holding the
   replacement number, the rebind conflicts and leaves **both** accounts unchanged, both
   one-use records unspent, and no event.
4. `audit_failure_rolls_back_then_retry_completes_once` — the owner-mandated boundary: with
   the one-shot audit fault armed, execution errors and the committed state shows the
   original number **and both one-use records unchanged** (approval `consumed_at: None`,
   proof live, empty audit). One retry after the transient failure completes: changed once,
   both records spent, exactly one attributed event, one account, identical session set.

## Service shape this driver fixes (for T076)

`AssistedChange { uow, accounts, otps, crypto, audit, clock }` — no identity
session/origin/id ports (cannot sign anyone in) and no Console session port (the stored
single-use approval, created by the separately authenticated approval action, is the only
support authority; its `actor` is the audit attribution). `AssistedInput { approval, proof,
proof_challenge, expected_phone_version, replacement }`. Returns the existing
`ChangeOutcome { Changed { account }, InvalidProof, Conflict }`. The audit event must be
appended inside the same transaction as the rebind and both consumptions, after the
`rebind_phone` write and before commit (matching the T073 mock ordering), and the service
must enforce `approval.proof == input.proof` (surfaced by sub-case 1(b)).

No adapter, migration, or checked SQL was touched by this task; no shared contract changed
(the `AssistedPhoneChange` event variant already exists in `identity::ports` and both
persistence adapters already append/store any `IdentityAuditEvent`).

## Checks after the red

`python3 scripts/check-test-traceability.py --feature-dir specs/002-identity-session-lifecycle --mode partial` → exit 0 (witness rows for the assisted branch become due when the T076 implementation task is checked). `git diff --check` clean. Ledger: this box checked only for the driver obligation; behavior is claimed only by T076 evidence.
