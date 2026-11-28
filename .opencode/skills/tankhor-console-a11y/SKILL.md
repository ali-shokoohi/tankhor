---
name: tankhor-console-a11y
description: Verify Tankhor Console locale, safe preferences, accessibility and progressive forms, from HTTP semantics to rendered Chromium and physical-device evidence.
---

## Use and prerequisites

Use for changes to a delivered Console view, preference handoff, publication dialog, token role, layout or local Swagger UI. Do not use a template snapshot to diagnose keyboard behavior or a Playwright pass to sign a physical-device row. Paths and commands below start at the repository root. Read the [UI contract](../../../specs/001-admin-foundation/contracts/http-ui.md), use both Fluent catalogs and `crates/web/design/tokens.toml`. HTTP targets require the locked Rust toolchain/nextest with `admin/mocks`; executable tests also require the prepared [isolated browser fixtures](../tankhor-browser-fixtures/SKILL.md).

## Pick the layer that can observe the failure

| Layer | Exercise | What it can establish |
|---|---|---|
| Instantiated HTML / HTTP | `foundation_screens_support_both_languages_and_all_themes` and `persian_direction_and_digits_preserve_identifiers` in `crates/web/tests/locale_theme_matrix.rs`; `foundation_tasks_are_keyboard_and_assistive_accessible` in `crates/web/tests/accessibility.rs` | All inventory views in FA/EN × light/dark/system (14 screens at T458; flags made 15). Check `lang`, `dir`, localized prose digits, isolated LTR IDs and URLs, unmirrored brand, one h1, reading order. Inspect labels, field-linked errors and non-colour status, 44×44 targets, visible focus, reduced-motion and opaque fallback. These checks read markup and CSS, not a device accessibility tree. |
| Browser: measured primitives | `e2e/browser_focus.spec.ts`, `browser_contrast.spec.ts`, `browser_reflow.spec.ts` (all under `e2e/`, fake project) | Open the publish-ready native dialog by keyboard. Close/Escape return to the **same opener**; Tab resumes at the next stop; only confirmation publishes once. Compare unrounded rendered text ratios (4.5 normal, 3 large) and boundaries/outlines (3). Reflow the form, populated audit table and open dialog at 360/768/1024/1440 and 320 CSS px (400%-equivalent); check actionable content, not just body width. |
| Browser: authenticated matrix | `console_locale_theme_keyboard_and_axe_matrix` in [`e2e/accessibility.spec.ts`](../../../e2e/accessibility.spec.ts), on fake **and** real | The upload-size editor, not all 15 views: 2 locales × 3 themes × 4 widths = 24 cells per backend. `system` must respond to the emulated OS; reduced motion must preserve meaning. Verify first Tab to skip link, Enter to main, accessible input name, digits/bidi, unsaved edit, no critical or observed WCAG A/AA axe violations. |
| Full-page / no optional JS | `foundation_tasks_work_without_optional_enhancements` in `crates/web/tests/progressive_management.rs`; browser `no_js_totp_and_no_htmx_management` and `publication_fallback_without_javascript` | The HTTP management workflow retains checks and validation. Negotiate fragments only where implemented (`Vary: HX-Request` on the change view). The no-JS browser case signs in with OTP/TOTP, opens protected audit, submits draft then preview; publish fallback separately checks required urgency. Do not require WebAuthn without JS. |
| Physical / owner observations | [Acceptance worksheet](../../../specs/001-admin-foundation/checklists/acceptance.md) | On physical iOS Safari/VoiceOver and Android Chrome/TalkBack, verify announcements, reading order, touch, zoom and factor interaction. Desktop keyboard/screen reader and design-owner contrast/token freeze need their own observations. Record build, real device/OS/tool version, locale/theme, steps, tester/date, result and redacted reference. These four rows are pending. |

Start with the named HTTP target, then run the corresponding guarded project; repeat matrix and CSP checks on both backends. For a final decision use the unfiltered projects in the fixture skill. Examples:

```sh
cargo nextest run --locked -p web --features admin/mocks --test preferences_state --test preferences --test preference_navigation --test locale_theme_matrix
cargo nextest run --locked -p web --features admin/mocks --test field_semantics --test dialog_semantics --test navigation_semantics --test target_sizes --test motion_fallback --test accessibility --test progressive_management
env -u DATABASE_URL E2E_JOURNEY=browser_dialog_returns_focus_without_traps python3 e2e/run-backend.py fake
env -u DATABASE_URL E2E_JOURNEY=console_locale_theme_keyboard_and_axe_matrix python3 e2e/run-backend.py real
```

## Worked case: a locale switch loses the editor

**Symptom:** on both backends the user typed `16` in the upload-size editor; all 24 preference POSTs per backend returned 403 instead of redirecting. **Diagnosis:** `authenticated_editor_preference_handoff` observed correct origin and form encoding but an empty browser-bound CSRF field from the shell. The handler was never reached. Log field presence/status, not token or request body. A back-button cache restore would not test the redirect.

**Repair:** submit the editor's validated CSRF and safe unsaved fields via native form association to `POST /console/preferences`. Keep exact-origin/CSRF checks. [`CarriedFormState`](../../../crates/web/src/preferences.rs) allowlists raw presentation fields, including invalid but safe input and review/selection identity; never carry OTPs, shared secrets, session IDs or assertions. [`safe_return_path`](../../../crates/web/src/console/preferences.rs) confines redirects to the Console. Rehydrate after 303 without saving a draft. Prefer valid explicit preference over a valid stored preference on navigation; ignore malformed cookies and use the appropriate fallback. Test the actual next page without preference query parameters.

**Result and limit:** the same browser reached the same editor in FA/dark with `16` unsaved, same live version, no draft POST; reopening showed live `15`. Both backend matrices then passed 24/24. `preference_changes_preserve_safe_form_state_only` (`crates/web/tests/preferences_state.rs`) and `stored_preference_survives_navigation_to_other_console_pages` (`crates/web/tests/preference_navigation.rs`) cover distinct boundaries. Neither is a session authorization test.

## Worked case: Swagger loads, but violates CSP

**Symptom:** a matching local OpenAPI response and visible health operation, yet one `style-src-elem` violation per backend. **Diagnosis:** install a `securitypolicyviolation` listener and attempted-request capture **before** navigating to `/api/docs`; blocked attempts count too. The standalone topbar logo inserted an inline SVG stylesheet. **Repair:** select `BaseLayout` in the local initializer; preserve the renderer, same-origin schema, strict CSP (`script-src 'self'`) and authenticated flow. Never add `unsafe-inline`, `unsafe-eval`, a CDN or an auth shortcut to make a test pass.

**Observe:** `swagger_initializer_uses_layout_without_inline_svg_styles` in `crates/web/tests/swagger.rs` checks the initializer; `swagger_initializes_under_strict_csp_without_external_requests` in `e2e/accessibility.spec.ts` verifies actual initialization, `/api/v1/openapi.json` matching `docs/openapi.json`, rendered GET health, zero violations and zero off-origin attempts on both projects. See [T482 results](../../../specs/001-admin-foundation/evidence/phase9-final-groups.md#t482-authorized-repair-and-verification) and the [dialog observation](../../../specs/001-admin-foundation/evidence/t476-dialog-focus.md#owner-sign-off--t476-and-t477): the initial focus-case failure was **missing dialog**, not a demonstrated trap. Native focus passed once mounted; do not invent a prior focus failure.
