# US4 — settings, phone proofs and support direction rendered in isolated Chromium

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree, 2026-12-03.

## Browser matrix (executed)

With pinned Node 26.11.1 on `PATH`, `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true`,
`E2E_JOURNEY=identity_settings` and `DATABASE_URL`/`TANKHOR_MIGRATION_DATABASE_URL`
unset, `python3 e2e/run-backend.py fake` returned 0 and `python3 e2e/run-backend.py real`
returned 0 — each **4 selected, 4 executed, 4 passed, 0 skipped** in isolated Chromium
(`e2e/identity_settings.spec.ts`, registered in both projects of
`e2e/playwright.config.ts` and in the runner's journey branch).

| Journey (both projects) | Rendered observation |
|---|---|
| `identity_settings_keyboard_locale_and_theme_matrix (no-js)` / `(hx)` | Fresh account, no profile data anywhere on the page; initial document is the product default `lang=fa dir=rtl` with only fa selected. A keyboard-activated submit (focus the real locale→theme→button chain, press Enter on the focused button) saves `en + dark`; the stored pair answers in the rendered page and, in htmx mode, the POST is an XHR whose fragment carries no doctype — a full reload then re-renders `lang=en dir=ltr`. `system` and `light` round-trip, and saving `fa` restores `lang=fa dir=rtl` with fa selected. |
| `identity_settings_phone_change_requires_two_captured_proofs` | Both send forms render; typing the real current number then the replacement dispatches two provider-captured OTPs (distinct digits, taken from the fixture receivers, never printed). A mistyped old code renders `#identity-error[data-error=invalid-code]` and completes nothing; resubmitting the same rendered form with **both received codes** shows `#identity-phone-done[data-change=completed]`, and the still-signed-in session renders settings on the same account. |
| `identity_settings_support_direction_offers_no_self_override` | `/account/phone/support` renders `[data-support-direction]` with **no** `input[name=actor]`, no `input[name=approval]` and no review form. Navigating the signed-in end-user cookie to the staff channel `/console/support/phone-change/review` is answered by the delivered guard contract: **401, `no-store`**, and the rendered text contains no `support-approval` surface. A user cookie confers no staff authority in the browser, not just at HTTP level. |

## Disclosed test-side corrections during this task (no assertion substance removed)

1. First fake execution selected 6 tests: 4 passed, 2 settings runs failed on two
   harness artifacts. (a) `toBeVisible` on an `<option selected>` inside a *closed*
   `<select>` reports `hidden` in headless Chromium — a platform visibility quirk, not
   product behaviour; replaced by presence-of-rendered-`[selected]` assertions.
   (b) A bare `page.reload()` raced the still-pending 303 navigation after the
   keyboard submit (`net::ERR_ABORTED`); the submit helper now awaits the full-page
   navigation in no-JS mode and the POST response in htmx mode before asserting.
2. First real execution selected 4: 3 passed, the support probe failed because
   Playwright's `context.request` does not inherit the browser's
   `--ignore-certificate-errors-spki-list` exception for the fixture's self-signed TLS
   proxy. The probe was replaced with a page navigation, which also answers the exact
   delivered guard status (401) instead of a status set. **Hygiene note:** that one
   failing `apiRequestContext` error log echoed the request's `Cookie` header values
   into the disposable console output. AGENTS §5 forbids this even transiently; the
   pattern was removed in the same edit (no `context.request` probe remains) and every
   subsequent run passed with no credential-bearing output. No production secret was
   exposed beyond the loopback fixture session values, and no code or number was ever
   captured into test output.

## Named service/DB witnesses (recorded in `traceability.md`, same revision+worktree)

The ledger asks that the rendered evidence be recorded **alongside** the named approval,
refusal, rollback and successful-retry witnesses — these were executed at T070–T078 and
are cited here rather than re-run:

| Witness (mode, gate) | Covers |
|---|---|
| `approve_lost_number_persists_one_bound_single_use_approval` — `approve_lost_number` mock suite, exit 0, 8/8 (T070→T072) | Explicit, reason-bearing staff approval persists one bound single-use approval with mutation-time reauthorization. |
| `staff_without_completed_second_factor_cannot_approve` — mock (T070, 8/8) **and** fake (T071, 8/8) | Refusal: incomplete staff authentication cannot approve; zero approval writes and zero stored approvals in both. |
| `fully_authenticated_staff_without_review_creates_no_approval` — mock (T070, 8/8) **and** fake (T071, 8/8) | Refusal: a complete session without the explicit reviewed decision stores no approval. |
| `assisted_rebind_consumes_both_spends_and_appends_attributed_audit` — `assisted_change` mock suite, exit 0, 11/11 (T073→T076) | Successful approval+rebind consumes approval then proof on the same account and appends the attributed event. |
| `assisted_reuse_spends_once_and_emits_one_attributed_event` — fake suite, exit 0, 11/11 (T074→T076) | **Rollback and retry:** injected audit failure leaves the original account/number and both one-use records unconsumed; the retry then rebinds the same account, spends both and emits exactly one attributed event. |
| `phone_rebind_conflict_rolls_back_with_audit` — restricted-role PostgreSQL, exit 0, 1/1 (T075→T076) | Real-DB rollback: staged writes plus failed audit append roll back completely (both spends unused, zero rows); one successful retry produces exactly one attributed row, no merge. |
| `received_change_otps_rebind_same_account` / `received_replacement_otp_through_review_to_committed_rebind` — wired HTTP app, exit 0, 2/2 (T077→T078) | End-to-end on the composed real-mode app: ordinary two-proof rebind on the same account, and the reviewed path where the claimant never receives a bearer, the second-factor staff session approves over the CSRF-guarded console channel, and the assisted rebind commits with exactly one attributed audit row. |

## Boundaries kept separate

- The staff approval itself is proven at service, fake, real-PostgreSQL and wired-HTTP
  level; the Chromium run proves the **rendered** authority boundary (no self-approval
  surface; user cookie refused 401 on the staff channel). Physical-device and assistive
  technology observations remain external (us1–us3 boundary unchanged), and the fuller
  keyboard/axe/CSP matrix is T081's obligation.
- 120-token deletion disclosure stays Feature 003's; carrier/template performance (RK3)
  and pre-beta legal (RK5) stay external gates. Loopback providers prove behaviour only.
- No real SMS was sent. No phone numbers, OTP digits, cookies or provisioning URIs were
  captured into this evidence file; the fixture receivers kept digits in-process only.
