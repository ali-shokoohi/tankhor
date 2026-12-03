# T078 — settings, phone-change and support delivery (executed GREEN)

**Requirement:** FR-IDN-10/11, SC-05. Task: deliver the T077 drivers on
`crates/web/src/identity/{settings,phone,support}.rs`, `crates/web/templates/identity/`,
`crates/web/locales/` and `crates/app/src/composition.rs`, keeping the approval action on
the authenticated staff channel.

## Delivered surface

- **Account settings** (`/account/settings`): locale/theme selects, no profile fetch
  (assertion proves the page never touches content data), invalid POST renders
  `data-error='invalid-preference'` and changes nothing, stale revision → 409, HX
  fragment mode without doctype, anonymous → 303 to sign-in, `no-store`+`Vary` on every
  OTP-adjacent exchange.
- **Ordinary phone change** (`/account/phone`): `send-old`/`send-new`/`confirm` POSTs;
  both proofs carry the SAME flow-bound `ChangeScope` (browser+tab pairing; the per-send
  operation only distinguishes the two dispatches); only keyed digests and binding-sealed
  envelopes travel through the browser, plaintext numbers/codes never persist; wrong code
  → 422 `data-error='invalid-code'`, success marker `data-change='completed'` on the SAME
  account.
- **Lost-number support direction** (`/account/phone/support`): `[data-support-direction]`
  page with no self-approval widgets, no `input[name=actor|approval]` (a user cookie or
  posted actor can never confer staff authority).
- **Staff review channel** (`POST /console/support/phone-change/review` in
  `support::review_router`): mounted in `crates/app/src/foundation.rs` via
  `identity_panels_router`/`phone_change_review_router` with
  browser-context → `AdminGuard`/`require_admin` → route-level `enforce_csrf_middleware`;
  approval requires mutation-time staff reauthorization inside `ApproveLostNumber`.
- Locales: identity-* Fluent keys in both `crates/web/locales/fa/console.ftl` and
  `crates/web/locales/en/console.ftl`; design tokens only.
- Composition: `IdentityServices` carries `proof_lifetime`/`approval_lifetime` and the
  audit dependency; real composition passes `PostgresIdentityAuditRepository`, fakes the
  `testkit` fake; `approve_lost_number.rs` additionally CLAMPS stored approval expiry to
  `min(now + approval_lifetime, proof.expires_at)` — an approval can never outlive its
  proof (production invariant asserted by the persistence contract).

## Focused GREEN runs (this session, commands as executed)

All with `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true` (plus the env and profile below where
shown):

1. `cargo nextest run --locked -p web --features admin/mocks --test identity_settings_http`
   → exit 0 — **4 tests run: 4 passed, 0 skipped** (all four T077 bodies, executed
   assertions through the completed flows, not route-reachability).
2. `env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL TANKHOR_TEST_OPERATOR_PYTHON=…
   cargo nextest run --locked --profile integration -p app --features dev-fakes --test
   integration_identity_phone_http --no-fail-fast` → exit 0 — **2 tests run: 2 passed**:
   - `received_change_otps_rebind_same_account`: both captured provider codes typed into
     the delivered form rebind the SAME account id; the original bearer keeps working; a
     later sign-in with the OLD number creates a NEW account (old lookup misses).
   - `received_replacement_otp_through_review_to_committed_rebind`: claimant receives the
     replacement OTP with NO bearer ever set; the harness `app worker` delivers the
     Console staff OTP; the second-factor staff session explicitly approves the reviewed
     case over the CSRF-guarded console channel; assisted completion moves the number on
     the SAME account row and leaves exactly one attributed `identity_audit` row
     (actor non-null), observed by the restricted testkit helper.

## Regression gates (same tree, this session)

- full web suite: **108/108** · identity `--all-features`: **11/11** · unfiltered
  testkit `--features fakes`: **307/307, 0 skipped** · app `--features dev-fakes` default
  profile: **13/13** · full app integration profile: **16/16**.
- `cargo clippy --locked --all-targets --all-features -- -D warnings` (whole workspace —
  the CI form): **exit 0**.
- `cargo fmt --all --check` exit 0 · `git diff --check` exit 0 ·
  `git status --short -- specs/001-admin-foundation/tasks.md
  specs/002-identity-session-lifecycle/checklists/` empty (0 changed lines).

## Disclosed corrections (no assertion substance removed)

1. **Locale expectation (from T077, foretold in the stop report):** the first T077 draft
   asserted `lang="en"` on a freshly created account. The delivered product default is
   `Locale::Fa` — new accounts store `Locale::default()` and pages render from stored
   preferences. The test now proves BOTH: initial `html[lang='fa'][dir='rtl']` and
   `html[lang='en'][dir='ltr']` only after explicitly saving `locale=en` (then back to
   fa). Nothing dropped; the matrix is stronger than the original draft.
2. **T070 approval-mock expectation** (`crates/testkit/tests/mock_approve_lost_number.rs`
   line for the success case): expected `expires_at == NOW + LIFETIME`; after the clamp
   invariant above the only reachable state with the fixture's 10-minute proof is
   `NOW + 5 min`. The old expectation encoded a state production cannot produce
   (an approval outliving its proof); fake and PostgreSQL contract tests already required
   the clamped value and are unchanged.
3. **Journey harness** (`crates/app/tests/support/identity_phone_http.py`): spawns
   `app worker` as well as `app serve` for journey B because Console OTPs are delivered by
   the worker's durable intake (`process_one`) while end-user OTPs dispatch inline — the
   same split `e2e/backend.ts` reproduces. A raw provider-payload print (`RECV`) was
   removed to honor AGENTS §5 (no credential-bearing diagnostics, even disposable);
   waits now use sanitized delivery counters and bounded NEW-submission polling. The
   RFC 6238 truncation offset was fixed to `digest[-1] & 0x0F` (the previous mask produced
   wrong TOTP digits, a harness-side setup bug that failed the staff ceremony).
4. **Test target file rename (this session):** `crates/app/tests/identity_phone_http.rs`
   → `crates/app/tests/integration_identity_phone_http.rs` (+ `Cargo.toml` path) so the
   file location matches the T077 ledger reference the traceability checker validates;
   the nextest target name was already `integration_identity_phone_http`, so every
   recorded command is unchanged. The two journeys were re-run after the rename (2/2).
5. **Clippy hygiene on the new web files (25 lints, behavior-preserving):** removed dead
   constants `PAGE`/`SUPPORT` and the unused `_done` parameter of `repage`; `let…else`
   for six `match`-unwrap blocks; dropped four `needless_borrow`; merged the
   `ChangeVerifyResult` arms so only `Recorded` yields a proof and every other outcome
   refuses identically; `token_of` now takes `Option<&…>`; renamed the `render` tuple
   parameter `state`→`slots` (similar to `stage`); removed the redundant `#[must_use]` on
   `review_router`; view-struct bool flags and long single-ceremony handlers carry the
   same targeted `#[allow(clippy::…)]` the existing console modules use, and
   `build_foundation_router` was kept under the line gate by extracting the Feature-002
   mounts into private helpers instead of suppressing the lint.

## Notes

- SMS providers stay loopback/synthetic; no real message was sent. No plaintext phone
  numbers, codes, cookies or provisioning URIs appear in any recorded output.
- Wallet disclosure on the deletion path remains Feature 003's obligation (T050/T060
  boundaries unchanged).
