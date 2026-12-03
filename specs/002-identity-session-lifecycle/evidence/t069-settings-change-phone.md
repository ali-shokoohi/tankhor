# T069 — settings service, ordinary phone change and purpose-aware issuance

**Requirements:** FR-IDN-10 (ordinary two-proof path), FR-IDN-11 (identity settings), SC-05.
**Delivered:** `crates/identity/src/application/settings.rs`, `crates/identity/src/application/change_phone.rs`,
`RequestOtp::execute_change` + private `Issuance` refactor in `crates/identity/src/application/request_otp.rs`,
and `pub mod change_phone; pub mod settings;` in `application/mod.rs`.

## Delivered behaviour

- `IdentitySettings { access: CurrentAccount }` — `read` delegates to the read-only current-account
  resolution; `update` begins ReadWrite, rechecks authorization inside the transaction via
  `authorize_mutation`, then `AccountRepository::update_preferences(account, expected_version, preferences)`
  commits only on a matching version. An unauthorised bearer or stale version returns/propagates with a
  rollback and no commit. The struct holds no profile, session-writing, id or origin port — profile content
  and every later surface stay with their owners.
- `ChangePhone { uow, accounts, sessions, otps, clock, crypto }` — the 13-step ordered effect fixed by the
  T068 drivers: authorize (digest bearer → find session → lock account → clock) → lock BOTH proofs before
  any validation → purpose/scope/expiry/consumption refusals → version gate (`expected_phone_version` must
  match both the account and the bound scope, otherwise `Conflict` **before** any challenge is consulted) →
  re-check each spent challenge binds its own proof (`ChangeProofId::new(challenge digest bytes)`) and the
  old side still carries the number the account currently has → the replacement must be exactly the number
  the new challenge proved → a live claim on the replacement number is `Conflict` → only then consume both
  proofs, `rebind_phone` on the SAME account (fake and PostgreSQL bump `phone_version` and `version`, so a
  spent-scope proof is structurally unspendable afterwards) and commit. No session insert, bearer issue,
  origin take, account creation or merge is possible: no such port is a field of the service.
- `RequestOtp::execute_change(ChangeSendRequest { phone, browser, operation, network, binding })` closes the
  issuance deferral recorded at T066: it mirrors `execute` minus `accounts.lock_phone`, so a replacement
  claimant proves the new number without possessing the lost one, and the challenge carries the explicit
  change purpose. `admit` now takes a private `Issuance { browser, operation, charge, digest, binding, phone }`
  bundle; the public `SendRequest` shape is unchanged, so all ~14 existing call sites (and the accepted
  T023–T025 evidence) stand.

## Verification (this revision, all with `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`)

- Intended RED before implementation (recorded in [t067-settings-drivers.md](t067-settings-drivers.md) and
  [t068-change-phone-drivers.md](t068-change-phone-drivers.md)): compile-only, zero bodies executed.
- Grouped drivers `cargo nextest run --locked -p testkit --features fakes --test mock_identity_settings
  --test fake_identity_settings --test mock_change_phone --test fake_change_phone --status-level fail` →
  **15/15 passed, 0 skipped** (3+3 settings mock/fake, 6 mock change, 3 fake change). First executable
  grouped pass 15/15 run `8dbc2d0a-afa5-4360-871b-b6be02f385e8` already included the mockall
  `commit/rollback` `.return_const(Ok(()))` correction (required because `Result<(), DomainError>` has no
  `Default`) and the scripted-SMS capacity fix; it pre-dates only the harness-only `Issuance`-struct split
  made for clippy `too_many_arguments`. Post-split rerun: **15/15 passed, 0 skipped** (nextest 0.9.151
  prints no run ID at this status level; counts above are from that rerun).
- Full unfiltered `cargo nextest run --locked -p testkit --features fakes --status-level fail` →
  **288/288 passed, 0 skipped** across 116 binaries (3 fixture binaries excluded by the default profile
  filter; 288 = historical 273 + 6 settings + 9 change). Every previously compile-RED 002 driver now compiles.
- `cargo nextest run --locked -p identity --all-features --status-level fail` → **11/11 passed** (domain suites
  unchanged green alongside the new modules).
- `cargo fmt --all --check` clean; `cargo clippy --locked -p identity -p testkit --all-targets --all-features -- -D warnings`
  → "No issues found"; `git diff --check` clean.
- Fake-adapter note: `FakeAccountRepository::update_preferences` (version check + bump + `StaleRevision`)
  and `rebind_phone` (live-duplicate refusal, `phone_version`+`version` bump, id/generation/preferences
  preserved) already satisfied the drivers — no fake or production adapter edits were needed for them.
  The fake SMS script was sized 16 outcomes for the reused-or-expired driver (capacity only).
- No checked SQL changed in this task (the service uses the existing locked ports); no `sqlx-prepare`
  obligation was triggered. PostgreSQL-level rebind conflict/rollback remains covered by the T017/T018
  restricted-role suites and is re-run in full at T075/T083.

## Scope boundaries

The reviewed (lost-number) path is deliberately absent here: this task drives and delivers only the
ordinary two-proof path; approval and assisted rebind get their own mock+fake RED at T070–T075 before
T072/T076 implementation, exactly as the constitution orders. Real balance, settlement, jobs and profile
content remain owned by 003/004/005/008/011/012 per [the ledger](../tasks.md).
