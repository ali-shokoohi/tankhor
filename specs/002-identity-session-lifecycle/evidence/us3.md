# US3 — deletion, unavailable balance and recovery in isolated Chromium

Revision `059f977421dfe4f858b07c23c675ade2958625be` plus working tree, 2026-12-02.

## Identity recovery (executed)

With pinned Node 26.11.1 on `PATH`, `CARGO_NET_OFFLINE=true SQLX_OFFLINE=true E2E_JOURNEY=identity_lifecycle` and `DATABASE_URL` / `TANKHOR_MIGRATION_DATABASE_URL` unset, `python3 e2e/run-backend.py fake` and `python3 e2e/run-backend.py real` each returned 0 (one selected, one executed and passed, zero skipped). The first attempt failed only because the case called a `restoredSameAccount` fixture observer that did not yet exist (`TypeError: identityApp.restoredSameAccount is not a function`, exit 1, after the prior browser assertions had already run) — an executed observation of a missing 002 observer, not a product defect and not a setup refusal. After the pipe-only observer was added, the same two commands each passed 1/1 on the second execution.

| Executed assertion in each project | Observation |
|---|---|
| unavailable balance blocks normal confirmation, no revocation | The signed-in account opened `/account/privacy`; the rendered disclosure showed no balance and offered no confirmation control; both A and B retained their original session cookies and continued to render `#identity-account h1`. The served apps compose no balance provider, so the positive confirmation path stays blocked until 003. |
| `day29_restore_only_verifying_browser_and_predeletion_cookie_stays_denied` | Two independent contexts on one app signed into the **same** account by entering their own captured synthetic SMS codes. The guarded, pipe-only fixture then confirmed deletion through the real `RequestDeletion` service with the isolated 120-token quote, advanced the controlled clock to accepted-at + 29 days, and reported the committed pending state, frozen deadline and B’s still-unexpired session expiry. A re-entered a fresh same-number SMS code and restored the original account (`restoredSameAccount` true; a **new** cookie). B then presented its **unchanged, previously working** cookie — verified byte-for-byte in the captured protected request header — and was redirected to `/sign-in` with no account panel; the denial did not replace B’s cookie. B regained access only after a fresh verification, and A stayed signed in on its original restored cookie. |

These are identity outcomes only. The fixture’s two valid browsers, frozen deadline and controlled time are separate from FR-IDN-14 expiry behaviour, which T055–T058 prove at the service and PostgreSQL layers. Ordinary sign-in (T046) keeps other devices signed in; this recovery test is deliberately distinct — after A restores, B’s old cookie is refused.

## Outstanding downstream and external evidence (not run here)

- **003 wallet / financial finality.** 120 tokens are an isolated test quote. Real typed balance, the day-29 wallet check, `deletion_unknown_payment_credits_once_before_forfeit_and_anonymises_history`, once-only forfeiture before anonymised history and the “no IRR refund” receipt remain Feature 003 obligations. Feature 002 proves only that an unavailable balance blocks confirmation without revocation.
- **004/005/011.** Retained media, in-flight job completion after restore and restored projects/results are the owning contexts’ evidence.
- **RK3 / RK5.** Carrier and template delivery performance and pre-beta legal review are external gates; loopback providers here prove behaviour only.
- No real SMS was sent; no production path was exercised. Physical-device/assistive observations stay separate.
