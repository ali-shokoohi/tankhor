# T476/T477 — publish confirmation and keyboard focus

**Mounting prerequisite.** Before the application edit, `browser_dialog_returns_focus_without_traps` reached an authenticated, publish-ready change document under its actual CSP. Its first failed assertion expected one `dialog[data-return-focus]` and found zero. There was no opener to operate and no focused element mismatch to report. This was missing integration, not a keyboard trap.

With owner approval, the publish-ready page now mounts the existing native dialog. The opener is the original validated publish submitter. The Close control uses its own `method="dialog"` form; the confirmation control belongs to the original publish form. The self-hosted script opens the modal without publishing and allows the confirmed submission through the original form. No nested forms, inline event handlers, focus overrides, or changes to server authorization, CSRF, approval/revision identity, or publication policy were needed.

**Keyboard observation: passed after mounting; no separate focus RED.** The browser checked the required urgency checkbox, tabbed to the opener, and recorded both the opener node and its following tab stop. Enter moved focus inside the native modal. Tab and Shift+Tab each reached all enabled visible dialog controls. Close and Escape independently returned focus to the same opener node; Tab then reached the previously recorded next page element. Neither opening nor either dismissal sent a publish POST. Explicit confirmation sent exactly one and the resulting publication was displayed as completed. The test checked `script-src 'self'` and absence of `unsafe-inline` and `unsafe-eval` on the actual document; it did not call `focus()` to obtain any result.

## Executed checks

Working directory: `/home/ali/Projects/self/tankhor`. All commands in the table used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`.

| Command | Result |
|---|---|
| `E2E_JOURNEY=browser_dialog_returns_focus_without_traps python3 e2e/run-backend.py fake` | Before mounting: exit 1, 1 failed, expected dialog count 1, received 0. First run after mounting: exit 0, 1 passed (3.1 s). Final run: exit 0, 1 passed (8.2 s). |
| `E2E_JOURNEY=publication_fallback python3 e2e/run-backend.py fake` | Exit 0, 2 passed (4.9 s): `publication_fallback_without_javascript` and `publication_fallback_without_dialog_asset`. In each case unchecked urgency blocked submission; checking urgency and submitting published once. |
| `cargo test --locked -p web --features admin/mocks --test dialog_semantics` | Exit 0, 1 passed: `dialog_has_named_controls_and_focus_return_metadata`. This checks markup, not browser focus. |
| `cargo nextest run --locked -p web --features admin/mocks --status-level fail` | Exit 0, 94 passed, 0 skipped, 51 binaries; run `b6c6d04e-d3eb-4d2f-8d2e-cc065af70321`. |
| `E2E_JOURNEY=J5_foundation_safe_change_and_recovery python3 e2e/run-backend.py fake` | Exit 0, 1 passed (9.2 s), using the delivered confirmation control. |
| `E2E_JOURNEY=J5_foundation_safe_change_and_recovery python3 e2e/run-backend.py real` | Exit 0, 1 passed (11.5 s), using the same control with disposable PostgreSQL. |

Changed areas: `crates/web/{src/console/mod.rs,static/dialog.js,templates/console/change.html,templates/partials/dialog.html,templates/partials/publication_status.html,tests/dialog_semantics.rs}`, both Console Fluent catalogs, and `e2e/{browser_focus.spec.ts,admin-foundation.spec.ts,playwright.config.ts,run-backend.py}`. The full workspace was not run for this checkpoint.

**Disposition:** T476 describes a failing keyboard-focus case; none occurred after the authorized prerequisite made the dialog operable. T476/T477 are left unchecked for owner sign-off on this chronology. T478 was not started.

### Owner sign-off — T476 and T477

The owner accepts the recorded evidence for both tasks. The initial browser failure showed that the publish-ready page had no dialog; it did not demonstrate a focus trap. After mounting, native keyboard behavior passed on the first run and on rerun under strict CSP: Close and Escape returned focus to the exact opener, and Tab resumed normal page navigation. No custom focus handler or separate keyboard RED was needed.

Both publication fallbacks and the fake and real J5 journeys passed in the runs recorded above. T476 and T477 are now checked on that evidence. No tests were rerun for sign-off, and no full-workspace result is claimed.
