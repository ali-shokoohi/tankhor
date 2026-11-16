# Phase 7 (US5) T458 checkpoint — T439–T458

## 1. Tasks completed
T439–T457 (TDD pairs + T455 regression); T458 checkpoint executed (all gates green).

## 2. Evidence (task · test · red reason · green)
- T439/T440 · preferences_state (6 tests, driver `preference_changes_preserve_safe_form_state_only`) · unresolved import `web::preferences` · 6/6
- T441/T442 · preferences (6 tests, driver `language_and_theme_switch_preserve_unsaved_input`) · missing `console::preferences` + `CookieKind::Preference` · 6/6
- T443/T444 · locale_theme_matrix (`foundation_screens_support_both_languages_and_all_themes`, `persian_direction_and_digits_preserve_identifiers`) · sign-in missing `data-theme`; admins FA UUID `<code>` missing `dir=ltr` · 2/2
- T445/T446 · field_semantics (`field_errors_are_labeled_linked_and_non_colour_only`) · missing `aria-errormessage` · 1/1
- T447/T448 · dialog_semantics (`dialog_has_named_controls_and_focus_return_metadata`) · `partials/dialog.html` absent · 1/1
- T449/T450 · navigation_semantics (`console_navigation_has_one_h1_and_logical_reading_order`) · brand missing `dir=ltr` · 1/1
- T451/T452 · target_sizes (`controls_have_44px_targets_and_visible_token_focus`) · base target/focus CSS rule missing · 1/1
- T453/T454 · motion_fallback (`nonessential_motion_has_reduced_and_pause_fallbacks`) · reduced-motion `animation: none` missing · 1/1
- T455 · accessibility (`foundation_tasks_are_keyboard_and_assistive_accessible`) · regression, no manufactured RED · 1/1
- T456/T457 · progressive_management (`foundation_tasks_work_without_optional_enhancements`) · missing `Vary: HX-Request` / HX fragment negotiation · 1/1

## 3. Files changed (crate web only; no app/admin/kernel changes)
- src: preferences.rs, presentation.rs, console/preferences.rs (new); lib.rs, security.rs, shell.rs, console/{mod,admins,audit,auth,changes,enrollment,publications,settings}.rs
- static/console.css; locales {fa,en}/console.ftl
- templates: partials/{dialog,foundation_chrome,foundation_head,preferences}.html (new); console/* and partials/{audit_table,field,impact,publication_status,setting_row}.html
- tests: preferences_state, preferences, locale_theme_matrix, field_semantics, dialog_semantics, navigation_semantics, target_sizes, motion_fallback, accessibility, progressive_management, support/screens.rs (new); support/mod.rs, passkey_begin_form.rs (refactor)
- specs/001-admin-foundation/tasks.md (checkboxes only)

## 4. Checkpoint results
| Gate | Result |
|---|---|
| cargo nextest run -p web | 64/64 |
| cargo nextest run | 290/290 |
| nextest --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks | 291/291 |
| nextest --profile integration (same features, real Postgres) | 63/63 |
| cargo fmt --all -- --check | ok |
| cargo clippy --workspace --all-targets --all-features -- -D warnings | ok |
| cargo deny check | advisories/bans/licenses/sources ok |
| check-architecture.py / check-test-traceability.py --mode partial / check-release-features.py / check-design-values.py | pass |
| git diff --check | clean |
| SQLX_OFFLINE=true cargo check --workspace --all-targets --all-features | ok |
| cargo build --release --workspace | ok |

Note: builds used CARGO_PROFILE_{DEV,TEST}_DEBUG=0 after the disk reached 100%; regenerable target artifacts were deleted. No test behaviour changed.

## 5. AC verification (HTML/HTTP level)
- AC-ADM-026 locale_theme_matrix (14 screens x fa/en x light/dark/system)
- AC-ADM-027 preferences_state + preferences (safe carry, no business writes, CSRF)
- AC-ADM-028 persian_direction_and_digits (dir=ltr identifiers, Persian digits in FA prose, no mirroring)
- AC-ADM-029 field_semantics, target_sizes, design_tokens (contrast)
- AC-ADM-030 accessibility, dialog_semantics, navigation_semantics
- AC-ADM-031 fluent parity + matrix (no hard-coded English on FA)
- AC-ADM-032 progressive_management, motion_fallback
- AC-ADM-047 design values script + design_tokens (single token source, no new hex)

## 6. Categories
- A HTML/HTTP: executed, passing.
- B fake composition: executed (291/291 with fake features).
- C real Postgres: executed (63/63 integration); Phase 7 web layer uses no PG directly.
- D app serve composition (T468/T469): PENDING. Preference router and CSRF `CsrfContext` installation are NOT composed in app serve (static finding: production serve may not install `CsrfContext`; record for T468/T469). `foundation_fake_serve` 404 route-absence assertions unchanged. Cookie-based preference fallback is not read by other console handlers (query-driven only); wire during T468/T469.
- E browser (T472–T482: Playwright/axe, real focus T476/T477, rendered contrast T478/T479, viewport T480/T481, matrix T482, J5): PENDING.
- F physical devices: PENDING.

## 7. Deviations
- New `CookieKind::Preference` (non-credential presentation cookie, value `<locale>-<theme>`) because no persistence mechanism was specified; uses existing cookie infra; no new dependency/port/migration. Owner should confirm.
- `Vary: HX-Request` and HX fragment negotiation added only for the change page; settings/publications are plain full-page POST forms.

## 8. Open questions
- Confirm Preference cookie decision. - Wire stored preference into handlers in T468/T469.

## 9. Next task
T459 (Phase 8) — not started. STOP.

## Verdict
- T458: COMPLETE
- Phase 7 (T439-T458): COMPLETE for categories A-C; INCOMPLETE for D (T468/T469), E (T472-T482) and F (physical devices), which stay pending.
- T459 readiness: ready, not started. No commits, pushes or tags made.

---

## Owner follow-up: stored preference consumption (T442 correction)

### Finding
The original T458 report was right that the preference cookie was not consumed. T442 requires that a manual choice survives navigation, so this was missing T442 presentation logic. It was not a Phase 9 composition matter. Only `POST /console/preferences` read or wrote the cookie. Every other page took lang/theme from `?lang=`/`?theme=` only. The change page also defaulted theme to `light`, not the documented `system`.

### RED (`/tmp/opencode/pref-red.out`)
`cargo nextest run -p web --test preference_navigation`: 1 passed, 3 failed for the intended reason.
- `shell ignored stored preference fa/dark`: left `("fa","rtl","system")`, right `("fa","rtl","dark")`.
- `shell did not fall back to the stored preference`.
- `change accepted malformed preference cookie "fa"`: left `("fa","rtl","light")`, right `("fa","rtl","system")`.

### Fix (web presentation layer only; no changes under `crates/app`, no new dependency/port/migration)
- `crates/web/src/presentation.rs`: `resolve_locale` and `resolve_stored_theme`. Precedence per field is valid explicit query/form value, then valid stored preference cookie, then defaults (fa / system). Malformed, unsupported, tampered or other-policy cookies are ignored.
- `crates/web/src/console/{admins,audit,auth,enrollment,publications,settings,changes}.rs` now use the shared resolvers. The change page order is query, cookie, Accept-Language, fa, and its theme default is now `system`.
- `crates/web/src/shell.rs`: new `shell_router_with_cookies(catalog, cookies)`. `shell_router(catalog)` keeps its signature (used by app) and delegates with the production policy.
- CSRF, authentication and authorization paths are unchanged.

### New tests (`crates/web/tests/preference_navigation.rs`, 4/4 pass)
- `stored_preference_survives_navigation_to_other_console_pages`: POST preference with CSRF, capture the cookie, then GET all 14 delivered screens with only that cookie and no query. Asserts lang/dir/data-theme for fa/en x dark/light/system.
- `explicit_query_overrides_stored_preference_and_invalid_query_falls_back_to_it`.
- `malformed_or_unsupported_preference_cookies_fall_back_to_documented_defaults`: `fa`, `fa-sepia`, `de-dark`, `fa-dark-extra`, empty, `FA-DARK`, `-dark`, `fa-`, `fa_dark`, `%00-%00` all give fa/rtl/system.
- `preference_cookie_from_another_policy_is_ignored`.

### Gates rerun after correction
| Gate | Result |
|---|---|
| `cargo nextest run -p web` | 68/68 |
| `cargo nextest run` | 294/294 |
| nextest with fake features | 295/295 |
| `nextest --profile integration` (fake features, real PG) | 63/63 |
| fmt / clippy workspace all-targets all-features | ok |
| `cargo deny check` | ok |
| check-architecture / traceability (partial) / release-features / design-values | pass |
| `git diff --check` | clean |
| `SQLX_OFFLINE=true cargo check --workspace --all-targets --all-features` | ok |
| `cargo build --release --workspace` | ok |
| `git status crates/app` | no changes |

### Category D (T468/T469) after correction
The web-level consumption is done. App serve composition remains for T468/T469: compose `preferences_router`, use `shell_router_with_cookies` with the real cookie policy, and install `CsrfContext` (static finding: production serve may not install it). T459 not started; no commits.
