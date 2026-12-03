# T081 — identity accessibility drivers (executed RED on two product gaps)

**Requirement:** FR-IDN-10/11, SC-05. Task: drive keyboard/focus, error announcements,
Fluent key parity, strict CSP, no CDN, no-JS forms, local axe and unrounded WCAG AA
contrast across sign-in/errors, settings, consent and recovery, both locales and all
themes, in `e2e/identity_accessibility.spec.ts`. Like T077/T080 this task ships
drivers; the missing behaviour is delivered by T082 (its task text names exactly these
templates/locale assets). No product code changed here.

## The spec (six titles, discovered under BOTH projects)

Discovery: `node e2e/node_modules/playwright/cli.js test -c e2e/playwright.config.ts --list`
→ all six `identity_accessibility.spec.ts` titles listed under `fake` and `real`.
Wiring: added to the `fake` and `real` `testMatch` lists in `e2e/playwright.config.ts`
and to the `E2E_JOURNEY` allowlist + branch of `e2e/run-backend.py`
(`identity_accessibility`).

1. `identity_surfaces_pass_local_axe_across_locales_and_themes` — anonymous sign-in
   (fa/rtl) plus its `invalid-number` error state, then every signed surface
   (`/account/settings`, `/account/privacy`, `/account/phone/support`) across
   saved locale {fa,en} × theme {light,dark,system} driven through the delivered
   preference form: asserts `html[lang]/[dir]`, `html[data-theme]`, system theme
   following `emulateMedia(colorScheme)`, no raw Fluent key leaking into copy, and a
   filtered axe pass (`@axe-core/playwright` — the vendored npm package, same
   critical/wcag2x-a(a) filter as the Foundation matrix).
2. `identity_keyboard_order_focus_and_error_announcements` — without scripts: Tab
   reaches locale → theme → submit on settings, `:focus-visible` outline on the select;
   a refused phone number announces through `#identity-error[role=alert]` and marks the
   input `aria-invalid=true aria-describedby=identity-error` while completing nothing.
   With htmx: a wrong sign-in code answers 422, swaps the panel, and the delivered
   enhancement script moves focus to the alert (polled `document.activeElement`).
3. `identity_text_and_controls_meet_unrounded_aa_contrast` — the in-page flat-layer
   luminance sampler from `browser_contrast.spec.ts` (raw ratios, never rounded) on
   settings and support in {fa,en} × {light,dark}: text ≥ 4.5 (≥ 3 large), control
   boundary ≥ 3, focus ring ≥ 3; only `:visible` elements are sampled.
4. `identity_no_js_forms_use_strict_csp_and_same_origin_assets` — scriptless context:
   every surface responds with `default-src 'self'`, `script-src 'self'`,
   `object-src 'none'`, no `unsafe-*`, `x-content-type-options: nosniff`; every
   `script[src]` and every request origin is the app itself (no CDN); the settings form
   is a real `form[method=post]` and saving English works as a full-page 303 chain.
5. `identity_recovery_journey_announces_and_meets_axe` — guarded restore fixture
   (`restoreTest`): two browsers sign in, `beginDeletion` freezes the deadline,
   `advanceToRestore` opens the window, the same number verifies afresh and lands on
   `/account` with a brand-new bearer (distinct from both pre-deletion digests);
   recovered settings/privacy render fa/rtl, then an English+dark round-trip renders
   ltr, with axe on every stopped surface.
6. `identity_fluent_bundles_have_fa_en_parity` — parses every message and attribute key
   from `crates/web/locales/{en,fa}/console.ftl`: the sets must be identical (both
   directions) and `identity-*` must exist. Runtime context/surface parity is
   additionally enforced by the catalog loader (`crates/web/src/i18n.rs`), which the
   composed app builds on every boot.

## Executed results (this revision)

Commands (fresh copied binary, private HOME, loopback-only namespace, unfiltered
projects — per quickstart §4):

- `… E2E_JOURNEY=identity_accessibility python3 e2e/run-backend.py fake` →
  **6 selected / 6 executed / 4 passed / 2 failed, exit 1** (25.6 s).
- `… E2E_JOURNEY=identity_accessibility python3 e2e/run-backend.py real` →
  **6 selected / 6 executed / 4 passed / 2 failed, exit 1** (30.2 s).

The failures are identical in kind and count in both projects — 26 soft problems in
test 1 and 2 in test 5, all in exactly two classes:

1. **Saved theme never reaches the document** (18 + 2 system-follow + 2 recovery =
   22 problems). `html[data-theme]` is absent on every identity page: none of
   `crates/web/templates/identity/{signin,settings,phone,support,privacy}.html` renders
   the account's stored `Theme`, so `tokens.css` (`:root[data-theme="dark"]`) never
   activates. Preference saves persist and the select reflects the stored value, but the
   rendered palette ignores it.
2. **`/account/phone/support` ignores the stored locale** (6 problems). Every other
   signed surface follows the saved preference; the support direction page renders
   fa/rtl even when English is stored. `crates/web/src/identity/support.rs` renders
   every panel from `web.locale` (the app-level `Locale::Fa` default) instead of the
   bearer context's stored preferences.

Everything else passed in BOTH projects: axe reported zero critical/WCAG-A/AA
violations on all 21+ scanned page states (including the error state and every
recovered view); unrounded contrast met AA on all sampled text/boundary/focus pairs;
keyboard order, focus indicator and `role=alert` announcements (no-JS and htmx) held;
CSP/nosniff/no-CDN/no-JS-form assertions held; Fluent parity and no-leak assertions
held; the recovery journey completed end to end including the brand-new-bearer check.

## Disclosed driver corrections and observations

1. Two inline sign-ins lacked the `#identity-code` visibility wait before
   `takeSubmission`, racing real-provider delivery (failed only in `real`). Fixed by
   waiting for the panel, matching the shared helper.
2. Contrast sampling initially grabbed `input` with no `:visible` filter and measured
   the hidden `csrf_token` input (boundary ratio 1). Fixed: `:visible` on every
   sampled selector; a control that never receives keyboard focus skips only the focus
   sample, text/boundary still measured.
3. `restoredSameAccount` is lifecycle-only here. Learning recorded: the guarded
   fixture answers by comparing the **whole `AccountView { account, preferences }`**
   against the view frozen at `beginDeletion` (so any preference save before the
   observation legitimately flips it) **and ends the app's stdin when it answers**, so
   browsing after it races process teardown. The strict same-account outcome is owned
   by `identity_lifecycle.spec.ts` (T063); this journey keeps the brand-new-bearer
   assertion and no observation.
4. Observed and disclosed, not root-caused: with an axe scan sitting between the
   restore send and its verification, the restore verification refused with 410
   `data-error=restart` in the real project across three differently-ordered attempts,
   while the byte-identical ceremony with no scan in that window passes in both
   projects. DOM probes now never interleave inside the OTP ceremony; T082 may
   investigate whether heavy page probes legitimately break the htmx ceremony.
5. Test-local fixes: the system-theme cell label mixed locales in the second loop
   (hardcoded `fa`); a dead duplicate contrast sampler was deleted; the anonymous
   sign-in block moved before the first sign-in because `/sign-in` must be observed
   unauthenticated.

## Boundaries (reported, not silently covered)

- The anonymous sign-in renders in the product default fa/rtl; no stored preference
  exists for an anonymous browser, so its en variant is not a delivered surface.
- The consent **terms-and-confirm** branch of `/account/privacy` needs a real wallet
  disclosure and is by design unreachable in composed fake/real (provider-less
  review renders the retry state; Feature 003 owns the positive quote). Both composed
  states (retry view here; deadline semantics in T063) plus the harness-provider terms
  render are covered by the identity HTTP tests (T077/T078 matrix and
  `crates/web/tests/deletion_http.rs`), not by fabricated browser state.
- Keyboard/axe coverage of the Console (staff) matrix remains
  `e2e/accessibility.spec.ts` (001); this spec is the end-user identity matrix.

## Obligations this driver fixes for T082

- Render the stored `Theme` as `html data-theme` on every identity surface whose render
  reads the bearer context (settings, phone, support direction+forms, privacy/account;
  sign-in stays at the app default), including the `system` value following the
  device scheme through `tokens.css` — 22 problem lines must clear.
- Render `support.rs` (and any panel using `web.locale` despite a bearer context) in
  the stored preferences locale — 6 problem lines must clear.
- Re-run `E2E_JOURNEY=identity_accessibility` in BOTH projects to 6/6 with zero
  problems; record witness rows keyed T080/T081 alongside the telemetry greens.

Trace: `python3 scripts/check-test-traceability.py --feature-dir
specs/002-identity-session-lifecycle --mode partial` → exit 0 before AND after
checking `- [X] T081`.
