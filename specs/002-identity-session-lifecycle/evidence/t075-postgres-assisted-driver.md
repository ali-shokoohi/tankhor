# T075 — `phone_rebind_conflict_rolls_back_with_audit` (restricted-PostgreSQL driver)

**Requirement:** FR-IDN-10 / SC-05 (reviewed support path). **Task:** T075 — register the
real-database driver for assisted rebind before implementation (T076 supplies
`AssistedChange`/`AssistedInput`). Driver task only: no behavior is claimed here.

**File:** `crates/infra-postgres/tests/integration_identity_phone.rs` (auto-discovered target;
infra-postgres tests need no Cargo.toml registration). Follows the
`integration_identity_lifecycle.rs` shape: `#[sqlx::test(migrator = "infra_postgres::MIGRATOR")]`,
`FixtureDatabase::connect(pool, options)`, two independent restricted-connection Adapters
(each `PostgresUnitOfWork::new(db.connect_runtime_pool(1))` + `verify_restricted_runtime_role()`)
plus a third observer pool; `RealPublicationFixture::seed_admins()` + `seed_scheduler_session()`
supply the second-factor-complete Console admin and session that
`ApproveLostNumber` (T072, real) reauthorises; crypto/ids/sms/clock are the approved test
fakes while every persistence effect runs through the real PG adapters.

## Driver command and result (intended compile-only RED)

- Command:
  `env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked --profile integration -p infra-postgres --test integration_identity_phone --status-level fail`
- Revision: `059f977421dfe4f858b07c23c675ade2958625be` + worktree.
- Exit: 101. Sole diagnostic: `error[E0432]: unresolved imports
  identity::application::change_phone::AssistedChange, ...::AssistedInput` ("due to 1 previous
  error") — the service entry T076 must deliver. Registered bodies: 1; executed: **0** (compile
  stopped before fixture setup; no database was allocated and no assertion ran).
- Reached only after correcting seven harness-only diagnostics in the new file (missing
  `.unwrap()` on `FixtureDatabase::connect`, a `Vec<u8>` vs `[u8;32]` tuple comparison,
  `fn request(&self, ad:&Adapter) -> RequestOtp<'_>` lifetime ambiguity → explicit `'a`,
  three unused imports). None changed an assertion.

## What the body will observe at T076 (semantics fixed now, executed later)

1. Sign in account A on `PH_OLD`; issue a reviewed-replacement proof for `PH_NEW` through
   the real `RequestOtp::execute_change` + `VerifyChangeOtp`; approve through the real
   `ApproveLostNumber` (second-factor Console session reauthorised at the mutation; actor
   derived there).
2. **Audit-failure phase:** a `GuardedAudit` wrapper appends the real event, then re-appends
   the SAME event key with a conflicting payload — the T017-proven append-only guard makes
   that append fail after both consumptions and the rebind were staged. The assisted call
   must `Err`, and the independent observer proves the owner boundary: original phone digest
   and version unchanged, approval `consumed_at IS NULL`, proof `consumed_at IS NULL`,
   zero audit rows for the key.
3. **Competing-number phase:** a live second account owns `PH_TAKEN`; proof+approval bound
   to it, assisted call must return `Conflict` with both one-use records still unspent and
   zero audit rows; account A untouched.
4. **Race+success:** two adapters (two restricted connections) race the same
   approval/proof via `tokio::join!` — exactly one `Changed{A}`; observer then requires:
   digest moved to `PH_NEW` with `phone_version` advanced exactly once, approval and proof
   both consumed, exactly one audit row keyed `OperationKey::new(*approval.as_bytes())`
   attributed to the approving actor (JOIN on `identity_audit.actor_id =
   identity_approvals.actor_id` with matching case/reason), account count still 2 (no
   create/merge) and the taken account's row byte-identical to before. `identity_audit` has
   no raw-number columns at all (migration 0016), so "no raw number/proof in audit" is
   structural.

No service, adapter, migration or contract change was made in this task.
