# T076 — Reviewed assisted rebind service

**Requirement:** FR-IDN-10 / SC-05 (reviewed support path). Implementation of the T073–T075
drivers in `crates/identity/src/application/change_phone.rs`: `AssistedChange` +
`AssistedInput` returning the existing `ChangeOutcome`. The approval action (T072) and this
rebind remain SEPARATE services; the rebind holds no session, origin or id ports, so
approval or proof can never sign anyone in, create or merge an account.

## Delivered gate chain (one ReadWrite transaction; commit only on `Changed`)

`lock_approval` (absent → `InvalidProof`) → `clock.now` → approval unconsumed and unexpired →
`lock_account(approval.scope.account)` must be `Active` → reviewed phone-version fence
(`expected_phone_version == account.phone_version == approval.scope.phone_version`,
else `Conflict` **before** any proof call) → `approval.proof == input.proof` fence (an
unreviewed or differently-reviewed proof is refused) → `lock_change_proof` fresh and unused →
binding must be `OtpBinding::ReviewedReplacement{case, scope}` with `case == approval.case`
and `scope == approval.scope` → `lock_challenge` tie via `challenge_binds` (Consumed, same
binding, digest bytes == proof) plus `challenge.phone == scope.phone` → typed replacement is
digested by the service and must equal the proved number; a live claim on it → `Conflict`
with zero spends → `protect_phone(scope.account, number)` → `consume_approval` →
`consume_change_proof` → `rebind_phone` (same account id, version bumped by the adapter) →
`audit.append(OperationKey::new(*approval.as_bytes()), AssistedPhoneChange{actor, case,
reason from the STORED approval, occurred_at})` → commit. Any repository error (including a
failed audit append) propagates **after rollback**, so the number and BOTH one-use records
stay unchanged.

## Evidence runs (all offline: `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`)

- Drivers before implementation: T073 mock sole `E0432` (AssistedChange/AssistedInput),
  7 registered / 0 executed ([driver record](t073-assisted-mock-driver.md)); T074 fake sole
  `E0432`, 4/0 ([driver record](t074-assisted-fake-driver.md)); T075 PG sole `E0432`,
  1/0, fixture never ran ([driver record](t075-postgres-assisted-driver.md)).
- First executable runs after implementation (all passed; zero assertions altered):
  grouped `cargo nextest run --locked -p testkit --features fakes --test mock_assisted_change
  --test fake_assisted_change --status-level fail` → **11/11** (re-confirmed 11/11 after the
  lint refactor below); `cargo nextest run --locked -p identity --all-features` → **11/11**;
  combined ordinary+assisted
  `--test mock_change_phone --test fake_change_phone --test mock_assisted_change
  --test fake_assisted_change` → **20/20**; full unfiltered
  `-p testkit --features fakes` → **307/307, 0 skipped** (296 at T072 + 7 + 4 predicted).
- PostgreSQL first real execution
  `env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL ... cargo nextest run --locked
  --profile integration -p infra-postgres --test integration_identity_phone` → **1/1**,
  run `c2d803e1-0216-4ed0-82fe-009af6d730cc`; re-passed after harness-lint edits, run
  `97766dd4-6202-40b7-ab86-c663c049dfb2`. Full integration profile
  `-p infra-postgres` → **91/91** (90 prior + this driver). The PG witness covers the owner
  boundary directly: an injected failed audit append (conflicting payload under the same
  `event_key`, refused by the append-only guard proven at T017) rolled back the rebind and
  both consumptions — the independent observer saw the original phone digest/version,
  `consumed_at IS NULL` on approval AND proof, and zero audit rows — then one retry
  succeeded with exactly one attributed row and account count unchanged (no merge/create).
- Gates: `cargo clippy --locked -p identity -p testkit -p infra-postgres --all-targets
  --all-features -- -D warnings` exit 0; `cargo fmt --all --check` OK; `git diff --check` OK.

## Harness chronology (lint-only, zero assertion changes)

`mock_assisted_change.rs:207` `Ok(proof.clone())` → `Ok(proof)` (`Option<ChangeProof>` is
`Copy`); `integration_identity_phone.rs` `assisted_with` carries
`#[allow(clippy::too_many_arguments)]` (every argument is independently locked spend material
under test); `fake_assisted_change.rs` 141-line variation body refactored under the 100-line
limit by extracting `reviewed()`/`assert_unchanged()` helpers preserving all four sub-cases
(bogus approval id — additionally asserting the genuine approval remains stored and unspent —
different fresh proof for the same number, stale expected version, different typed
replacement), each still verifying the original number, both unspent one-use records and an
empty audit log.

## Scope notes

No migration or checked-SQL change was required (the assisted branch reuses the T018
adapter queries), so `just sqlx-prepare` freshness obligations did not apply to this task.
HTTP surfacing is T077–T078 and the browser journey T079; real end-user receipt of change
OTPs is proven there, not here. Job-keying remains an identity-level witness only (same
account id across rebind); 005/007 own the actual surviving job result.
