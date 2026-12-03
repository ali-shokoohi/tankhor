# T082 — event emission, relay and accessibility delivery (GREEN for T080–T081)

**Requirement:** FR-IDN-01–06/11–15, SC-05/07, PRD §13 via [web contract](../contracts/web.md).
Task: satisfy the T080 events driver and the T081 accessibility drivers.
Commands for every run below use `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`; e2e additionally
uses the pinned Node 26.11.1 toolchain and `PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers`;
integration runs add `-u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL`, `--profile integration`
(and `--features dev-fakes` for `app`, plus `TANKHOR_TEST_OPERATOR_PYTHON`). Revision
`059f977421dfe4f858b07c23c675ade2958625be+worktree`.

## Emission (crates/identity/src/application/)

Every event is recorded **inside the deciding transaction** through
`AnalyticsRepository::record(tx, event_key, occurred_at, event)`, so a rollback discards it and
a replay cannot re-emit (both proven by the T080 driver):

| Fact | Site | Key |
| --- | --- | --- |
| `auth_prompt_shown` | `origins.rs` capture, before commit | the origin key itself |
| `auth_code_sent` / `auth_code_failed` | `request_otp.rs` after each classified dispatch disposition | `derive(operation, DISPATCH_PRIMARY/SECONDARY)` |
| `auth_completed` | `verify_otp.rs` authenticate, between origin-take and resume record | the verify operation |
| `auth_cancelled` | `origins.rs` cancel, after claim decode | `derive(origin, CANCELLED)` |
| `account_deletion_requested` | `request_deletion.rs` confirm, after proof invalidation | the decision operation |
| `account_restored` | `verify_otp.rs` restore branch, after `pending.apply` | `derive(operation, RESTORED)` |

`derive_event_key` (domain/analytics.rs) flips `bytes[0] ^= tag` so sub-facts of one operation get
independent idempotency keys (collision with an unrelated key: 2⁻²⁴⁸). Refusal, throttle, wrong-code,
replay and `AlreadyCommitted` paths emit nothing; **`AccountDeletedFinal` is never emitted in 002** —
the finalize sweep in `app/src/worker.rs` deliberately received no sink because the owning
dispositions (003 wallet settlement, media, jobs) are not evidenced. Unknown provider outcomes emit
only `failed{Primary, Unknown}` — no silent second send.

New bearer-shaped facts needed `new_account` on `AuthCompleted`: `authenticate()` takes the flag
(created → true) without touching any other decision.

## Relay (crates/app)

- `identity::ports::AnalyticsRepository::scan(tx, after, limit)` + `CommittedAnalytics{key, occurred_at,
  event}` — committed rows only, ordered by `(occurred_at, event_key)`, exclusive cursor, bounded page.
  Implemented on the fake (records now **store** `occurred_at` — a disclosed change from T080, which
  documented the fake as discarding it; record/dedup semantics are unchanged) and on Postgres
  (runtime `sqlx::query`, per-event shape validation mirroring migration 0019's CHECK — a malformed
  row yields `unavailable()` instead of a forged relay). The shared contract
  `analytics_repository_contract` grew scan phases (rolled-back rows never relayed; page+cursor walk;
  duplicates collapse) and is green on fake and real.
- `telemetry.rs`: `relay_analytics(&AnalyticsEvent)` emits `target=analytics` lines carrying ONLY the
  bounded closed-vocabulary columns per event (per-event allowlist table; any unexpected field or
  off-list value drops the whole line; a classified provider failure additionally emits exactly one
  `provider_failure_alert`; `AccountDeletedFinal` relays nothing). `relay_committed()` pages
  `scan` in a read-only transaction and advances the cursor per relayed row. Four tests cover
  rendering, alert cardinality, drop rules and paging/rollback survival.
- `worker.rs`: the identity relay loop runs after the deletion sweep each tick, holding the
  process-local cursor in a `std::sync::Mutex` **never across an await** (local copy; written back
  after every page including failure exits — errors from `scan` precede any relay so a retried page
  replays nothing already emitted; the cursor is re-derivable, not authority).

## Templates and preferences (crates/web — closes T081 classes A and B)

- All six identity templates (`signin/settings/phone/support/privacy/account`) now render
  `<html lang=… dir=… data-theme="{{ theme }}">`; every view struct carries `theme: &'static str`
  from `Theme::as_str()` of the **stored** preferences: settings/phone from `ChangeContext`,
  account/privacy from `AccountView.preferences`, support panels resolve `(locale, theme)` through a
  new `preferences()` helper (bearer session → `change_context`; a claimant without a session sees
  the deployment default, never a guess about the claimed account). Anonymous sign-in renders
  `data-theme="system"` (`Theme::default()`), matching the unauthenticated palette.
  This fixes the support direction page ignoring a stored `en` (T081 class B) and the missing
  `data-theme` everywhere (class A).
- The sign-in DOM snapshot test was checked first: its attribute whitelist
  (`lang, dir, id, hx-history, method, action, for`) excludes `data-theme`, so no snapshot changed
  and no assertion was weakened.
- Console review template untouched (001 surface; the observed 002 set is `templates/identity/`).

## Disclosed fixture corrections (mock/fake, behavior-forced by the driver's tx-scoped pins)

Six mock drivers gained `expect_record` steps pinned to the emission table above (same transaction,
between the existing port calls, `once()` in-sequence with exact payload): `mock_identity_origins`
(prompt+cancelled), `mock_request_user_otp` (sent/failed per dispatch slot), `mock_verify_user_otp`
(completed-new), `mock_restore` (restored+completed-returning), `mock_request_deletion`
(requested@120), `mock_change_phone` (sent-primary). No existing expectation was relaxed or removed.
First-pass note: the relay test's first draft used `with_default(subscriber, run)` around an awaited
call and panicked in-runtime (a non-`Send` future was constructed before the guard); the delivered
test wraps only synchronous render calls — the async paging test keeps the `set_default` guard
installed across the awaited relays.

## Results (final tree)

- `cargo nextest run --locked -p testkit --features fakes` → **309/309** incl.
  `auth_and_deletion_events_match_committed_outcomes_without_secrets` — 18 events at the pinned keys
  (5 prompt / 4 sent / 2 failed / 3 completed / 1 cancelled / 2 requested / 1 restored), zero on
  rollback, no duplicates on replay, no final event, no phone/code/cookie/IP material in any Debug.
- `identity --all-features` 11/11 · `web --features admin/mocks` 108/108 · `app --features dev-fakes`
  17/17 · `app` (no features) 8/8 · `--profile integration -p infra-postgres` 92/92 ·
  `--profile integration -p app --features dev-fakes` **16/16** (journeys now land analytics rows in
  Postgres through the composed real-mode app).
- e2e `identity_accessibility`: fake **6/6**, real **6/6** — the two T081 gap classes are gone;
  axe, unrounded AA contrast, keyboard/focus/announcements, CSP/no-CDN/no-JS, Fluent parity and the
  recovery journey pass in both projects.
- Regression e2e, both projects: `identity_signin` 4/4 · `identity_sessions` 2/2 ·
  `identity_lifecycle` 1/1 · `identity_settings` 4/4 · `identity_restore_setup` (unfiltered fake
  run: 30/31 on first pass — the sole failure was 001's `browser_dialog_returns_focus_without_traps`
  with `page.reload: Not attached to an active page`, a browser-protocol race in the console dialog
  test unrelated to any file this task changed; re-run fake **31/31**, real 25/25).
- `cargo fmt --all --check` clean · workspace `cargo clippy --all-targets --all-features
  -D warnings` exit 0 (one `too_many_arguments` allow with reason on the support `render`, console/
  phone precedent; `verify_otp::verify` kept under the 100-line gate by extracting
  `record_restored` rather than allowing) · `git diff --check` clean · 001 ledger and the 25
  reviewer checklist boxes untouched.

## Boundaries

Analytics stays **separate from the restricted identity audit**: different table, different port,
relay-only reads; nothing here authorizes a product event for final deletion (owner evidence pending
per T080/T085) and the telemetry allowlist never carries raw handles. Physical/assistive-technology
verification remains external (T085).
