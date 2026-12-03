# T067 — identity settings drivers (mock + fake, both before service code)

**Requirement:** FR-IDN-11 / SC-05 (settings independent of profiles). This task
registers and runs both drivers only; the `IdentitySettings` service is implemented at
T069 together with ordinary phone rebind. Ledger was checked through T066 before this
task.

## Drivers

- `crates/testkit/tests/mock_identity_settings.rs` — three direct mockall bodies:
  `settings_read_round_trips_locale_and_theme_without_a_write` (read is a read-only
  transaction, `update_preferences` and `commit` forbidden),
  `settings_update_authorises_then_writes_expected_version_and_commits` (positive ordered
  digest_bearer → find_session → lock_account → clock.now →
  `update_preferences(account, expected_version, preferences)` → commit, with exact
  account id, version and preference values), and
  `settings_refuse_unauthorised_and_stale_writes_without_commit` (unknown bearer →
  `lock_account`/`update_preferences`/`commit` never called, rollback; repository
  `StaleRevision` → rollback, error propagated).
- `crates/testkit/tests/fake_identity_settings.rs` — three shared-store bodies against one
  `FakeStore`: a real sign-in bootstrap (captured fake-SMS digits) yields one account and
  one live bearer; locale/theme round-trip persists and bumps the account version; a stale
  expected version returns `StaleRevision` and leaves the committed preferences and version
  unchanged; a foreign bearer is refused with `Ok(None)` and no state change. Because
  `AccountRepository` exposes no profile operation, “no profile fetch” is structural — the
  service cannot fetch a profile even by construction.

Both targets are registered in `crates/testkit/Cargo.toml` with
`required-features = ["fakes"]`.

## Command and result (intended compile-only RED)

- Command:
  `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p testkit --features fakes --test mock_identity_settings --test fake_identity_settings --status-level fail`
- Revision: `059f977421dfe4f858b07c23c675ade2958625be` + worktree.
- Exit: `101`.
- Sole root-cause diagnostic (once per binary): `error[E0432]: unresolved import
  identity::application::settings` — `could not find 'settings' in 'application'`. No
  other error class.
- Selected: 6 bodies (3 mock + 3 fake). Executed: **0** (compile-only RED; zero
  behavioral assertions ran).

Harness-only corrections during driver authoring (the first invocation had failed on a
manifest error because the fake file did not exist yet; that was setup, not behavior): the
fake bootstrap keeps the bearer from `VerifyResult::Authenticated` so the settings service
can be driven with a real live session.

## Service shape both drivers fix (T069)

`IdentitySettings { access: CurrentAccount }` with
`read(Option<&Bearer>) -> Result<Option<AccountView>, DomainError>` and
`update(&Bearer, expected_version, Preferences) -> Result<Option<AccountView>, DomainError>`:
update begins a ReadWrite transaction, rechecks authority with `authorize_mutation` inside
it (session live, account active, generation match, not expired), refuses with rollback on
no authority, and commits only after `update_preferences` succeeds. No sessions, ids,
origins or profile ports are involved.

The fake `update_preferences` version bump / `StaleRevision` behavior is exercised for the
first time when T069 makes these drivers green; if the T011 fake lacks either behavior,
T069 fixes the fake — the assertions here are not weakened.
