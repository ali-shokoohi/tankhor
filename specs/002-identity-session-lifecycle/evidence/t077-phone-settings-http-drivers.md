# T077 — settings/phone/support HTTP drivers (intended executed RED)

**Requirement:** FR-IDN-10/11, SC-05. Task: drive the HTTP surface before implementing it.
Drivers: `crates/web/tests/identity_settings_http.rs` (4 bodies) and
`crates/app/tests/identity_phone_http.rs` + `crates/app/tests/support/identity_phone_http.py`
(2 journeys, integration profile, real-mode composed app on a disposable database with
loopback provider receivers). No route or module of T078 existed when these ran; the
web test compiled after one harness paren fix and all four bodies executed; both Python
journeys executed the delivered sign-in flow end-to-end (actual codes captured from the
loopback payloads) before stopping at the first missing 002 route.

## Web driver (in-process Router over the shared fake services)
Command: `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked -p web --features admin/mocks --test identity_settings_http --status-level fail`
Result: exit 101 — **4 tests run: 0 passed, 4 failed** (executed behavioral assertions,
not compile-only; sign-in itself succeeded in every body; the first unwired route failed):
- `account_preferences_need_no_profile_and_preserve_input` — panic at :86 `settings page must render` (GET /account/settings non-200).
- `phone_change_requires_two_captured_proofs` — panic at :185 `phone page must render` (GET /account/phone).
- `staff_approval_never_from_end_user_channel` — panic at :267 `support direction must render`.
- `lost_number_direction_without_self_override` — panic at :321 `direction page must exist for the signed-in user`.

## App driver (real composed app over HTTP, both SMS providers loopback)
Commands (integration profile, disposable DB, `--features dev-fakes`, no external DB URLs):
`env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL CARGO_NET_OFFLINE=true SQLX_OFFLINE=true cargo nextest run --locked --profile integration -p app --features dev-fakes --test integration_identity_phone_http --no-fail-fast --status-level fail`
Result: exit 101 — **2 tests run: 0 passed, 2 failed**, printed reasons:
- `received_change_otps_rebind_same_account` → `MISSING_ROUTE /account/phone returned 404`
- `received_replacement_otp_through_review_to_committed_rebind` → `MISSING_ROUTE /account/phone/support returned 404`

Setup chronology (fixed before the RED was valid, recorded for honesty):
1. First run failed at `run_migrate → MigrationFailed` — cause: `ProvisionedDatabaseUrls::create_from_env`
   creates the database with an UNQUOTED identifier (folded to lowercase) while the connection URL
   preserved the uppercase journey token; fixed by lowercasing only the label
   (`identity_phone_http_a|b_<pid>`). This was a setup failure, not a behavioral result.
2. `sign_in` initially verified against a re-GET of /sign-in and got 403; fixed to use the
   send response page (following a 303 if returned), matching the delivered sign-in panel flow.
After both fixes the journeys executed the delivered flow: provider receiver captured the
actual Kavenegar `receptor`/`token` form digits; sign-in verified; the first unwired phone
route produced the assertion failures above.

## Obligations fixed by these drivers for T078 (must all hold when GREEN)
- Routes: `GET/POST /account/settings` (select[name=locale|theme], `data-error='invalid-preference'`,
  locale switch re-renders `lang=fa dir=rtl`, invalid POST changes nothing, HX fragment without
  doctype, anonymous → 303 to sign-in); `GET /account/phone` + POSTs `send-old`/`send-new`/`confirm`
  (`data-error='invalid-code'`, success marker `data-change='completed'`); `GET /account/phone/support`
  direction page (`[data-support-direction]`, no self-approval widgets, no `input[name=actor|approval]`);
  operator channel `POST /console/support/phone-change/review` reachable only with a console-session
  (end-user cookie, GET, cross-origin or CSRF-missing attempts must never approve).
- Journey A (ordinary change): both captured provider codes rebind the SAME account id;
  phone_version advances exactly once; the original bearer keeps working; a later sign-in with the
  OLD number resolves a NEW account (old lookup misses).
- Journey B (reviewed): claimant receives the replacement OTP and never a bearer
  (`tankhor_user_session` not set on any claimant response); one second-factor-authenticated staff
  session performs the approval; assisted completion moves the number on the SAME single account
  row and leaves exactly one attributed `identity_audit` row (actor non-null).
- Both modes (full-page + HX), no-store/Vary on every OTP-adjacent exchange, CSRF+same-origin on
  every POST, Fluent fa/en, design tokens only.

No production code was changed by this task; the ledger box reflects driver registration +
executed RED only. Witness rows for the three matrix names are due when T078 turns these GREEN.
