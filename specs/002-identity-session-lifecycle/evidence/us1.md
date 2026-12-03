# T040 — SMS sign-in in isolated Chromium

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree, 2026-12-02. With pinned Node 26.11.1 on PATH, `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true E2E_JOURNEY=identity_signin` and `DATABASE_URL` and `TANKHOR_MIGRATION_DATABASE_URL` unset, `python3 e2e/run-backend.py fake` and `python3 e2e/run-backend.py real` each returned 0 (four selected, four executed and passed, zero skipped). Both passed on first execution, after the separate T039 fixture proof.

| Executed test in each project | Observation |
|---|---|
| `accepted_primary_code_signs_user_in_without_secondary` | Typed the captured primary code, opened and reloaded the protected account page; no secondary submission. |
| `secondary_wire_code_signs_user_in_after_primary_5xx` | One browser send, one primary form submission and one secondary SMS.ir JSON submission on real after HTTP 503. The test typed the six digits from SMS.ir’s JSON parameter, opened the protected account page, and reloaded it successfully. Fake used the code captured from its secondary sender after `Unavailable`. No duplicate submission. |
| `both_failed_submissions_allow_wait_or_cancel_without_access` | Both receivers refused service; the rendered form showed the retry interval, an immediate resend caused no submission, and cancellation left the browser without account access. |
| `unknown_primary_keeps_code_entry_without_automatic_secondary` | An ambiguous primary acknowledgement (or `Unknown` on fake) left code entry open; no secondary submission. |

The received payload demonstrates submission to the controlled endpoint, followed by successful verification of its actual code where specified. Carrier delivery and timing remain external evidence. The cross-surface selection matrix was exercised separately by the T033 HTTP consumer tests.
