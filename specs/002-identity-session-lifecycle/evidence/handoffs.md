# T085 — Named handoffs and independent release-readiness status

**Requirement:** FR-IDN-12–15 boundaries, PRD §5.3/§10.4/§13, RK3, RK5.
Revision `059f977421dfe4f858b07c23c675ade2958625be` + worktree, 2026-12-03.
This file records **handoffs, not passing 002 tests**, per the [acceptance map](../plan.md) and
[downstream test names](../contracts/lifecycle.md#other-integration-owners). No new later-feature
ledger was created, no placeholder screen shipped, and nothing here claims release authority.

## 1. Feature 003 — wallet (primary financial dependency)

**Delivered by 002 (read side, FR-IDN-12 / AC-IDN-4):** the `WalletQuery` port contract
(authoritative typed `Tokens` balance with decision/version reference, or explicit unavailable —
never zero by fallback), disclosure rendering, stale-terms reconfirmation, and a hard block when no
balance source exists. Evidence: [t049](t049-request-deletion-mock.md),
[t050](t050-request-deletion-fake.md) (the **120-token value exists only inside an isolated fixture
and is labelled as such — it proves disclosure shape, not financial settlement**),
[t051](t051-request-deletion.md), [t060](t060-worker-privacy.md) (composed real mode renders
unavailable-with-retry and no confirm button without a wired source). No production
deletion-confirm route accepts until 003 wires its real adapter; no fake is composable into real mode.

**Delivered by 002 (write side, FR-IDN-15 / Q11 / E2):** the request-scoped handoff survives
anonymisation with a non-personal settlement reference (never the phone, OTP, bearer or a cash
instruction); expiry sweeps never infer settlement from a mock call, event, expiry or cached zero;
`AccountDeletedFinal` is **never emitted** in 002 ([t080](t080-events-driver.md),
[t082](t082-events-and-accessibility-delivery.md)); deadline behaviour (day-30 boundary, fresh
same-number verification required within the window, request/wrong-code/cancel leave the deadline
unchanged) is proven identity-side ([t052](t052-restore-mock.md)–[t058](t058-finalise-deletion.md)).

**Handed to 003 (003 owns these tests; this is their contract, recorded not claimed):**

- `deletion_unknown_payment_credits_once_before_forfeit_and_anonymises_history` — unknown top-up
  resolved through server verification; each due `pay:` credit applies **exactly once and before**
  the once-only `forfeit:` of the actual remaining balance; financial history and receipts are
  anonymised; **no IRR refund or cash-out**; failed payments receive no credit; unknown means
  *awaiting resolution*, never forfeited; re-read a durable 003 disposition/ledger reference keyed
  by the request on redelivery; never reverse anonymisation or extend the window.
- `deletion_restore_preserves_real_wallet_on_day_29` — day-29 restore (002 proves the identity
  half: fresh verification restores the same account, [t062](t062-restore-fixture.md),
  [us3.md](us3.md)) plus **no forfeiture and no replacement wallet**, which only 003's ledger can show.

## 2. Other integration owners (from [contracts/lifecycle.md](../contracts/lifecycle.md#other-integration-owners))

| Owner | Named later tests (owner runs them) | What 002 already guarantees |
| --- | --- | --- |
| 004 media | `day29_restores_photos_final_delete_removes_private_media` | Stable account reference and request disposition survive; identity never reads photos; access stays authorised (GR5 territory). |
| 005 generation; 011 Studio | `pending_account_units_finish_and_results_survive_restore`; `pending_studio_cards_restore_into_original_project` | Pending state blocks **new personal starts, not running work** at the identity layer; final-erasure validation pairs with media. An identity event is not job evidence. |
| 007 Try It On; 008 buyer library | `AC_IDN_1_style_target_survives_sms`; `set_aside_auth_saves_exact_garment_once` | Origin handoff carries signed, short-lived server state; exact selection survives send→verify ([t030](t030-origin-access-mocks.md)–[t035](t035-delivered-signin.md)); cancel has no side effects; consent precedes any permanent save (owners' screens). |
| 009 lobby; 010 assembly; 012 Saved | `AC_IDN_2_cancel_keeps_highlighted_ring_model`; `sample_auth_resumes_same_assembly`; `saved_auth_returns_selected_entity` | Same origin-category plumbing as row above; sign-in never confirms paid generation (GR9 is the price/generation owners'). |
| 014 landing (+003/007/009) | `AC_IDN_3_landing_to_studio_same_account_and_wallet`; `studio_signout_blocks_tryon_in_same_browser` | One user identity across delivered guards; sign-out invalidates the session for every surface ([t043](t043-session-services.md)–[t045](t045-account-signout.md), [us2.md](us2.md)) — but must run through real modules, not an identity router. |
| 013 notifications/ops | `account_messages_follow_committed_lifecycle_only` | Committed §13 analytics are relayed redacted (bounded columns, provider-failure alert, no secrets; [t082](t082-events-and-accessibility-delivery.md)); 002 sends **no deletion-message transport**. |

## 3. Guardrails and journeys — recorded separately, as required

- **GR1–GR9** (PRD §5.3): none is 002-owned. Actual script state (§4): all nine **BLOCKED** —
  GR1–GR4 await 003, GR5–GR6 await 004, GR7–GR9 await 005/007/010/013. 002 claims nothing here.
- **J1–J5 full journeys**: all five **BLOCKED** — each crosses wallet/generation/media surfaces
  not yet delivered. J5's foundation-only steps belong to the separate 001 checkpoint (T491), not to this ledger.

## 4. Physical/assistive, carrier/templates (RK3), legal (RK5)

- **Physical devices and assistive technology** remain external: the delivered evidence is emulated
  keyboard operation, focus-visible, `role=alert` announcements, local axe, and unrounded WCAG AA
  contrast in both locales and all three themes ([t081](t081-accessibility-drivers.md),
  [us4.md](us4.md)) — real screen-reader (e.g. TalkBack/VoiceOver) and real-device sweeps are the
  owner's checks, and the launch checklist keeps “WCAG 2.2 AA audit on core journeys” open.
- **RK3 (SMS reliability/carriers):** engineering-side failover is proven **with actual loopback
  digits** — Kavenegar accept, 5xx→SMS.ir JSON accept, both-fail with bounded retry and no sign-in
  ([t016](t016-real-user-sms.md), [t025](t025-request-otp.md), T040 real-provider sign-ins in
  [us1.md](us1.md), wired journeys in
  [t078](t078-settings-phone-support-http.md)) — and Unknown outcomes never auto-fall-back. That is
  **not** a carrier matrix: real two-provider delivery to all operators (AS6) and the online SQLx
  CI job are external; the checklist keeps “† SMS provider failover drill passed” open.
- **RK5 (forfeiture vs law, Q11):** pre-beta legal review is **not performed here**. The identity
  design keeps this safe to review: forfeiture finality was never wired into 002 (no `AccountDeletedFinal`,
  settlement reference only), so an alternate legal outcome needs no identity schema change.
  “† Legal sign-off on token forfeiture (Q11)” remains open.

## 5. Actual release-readiness script status (not a claim of readiness)

`python3 scripts/check-release-readiness.py` executed 2026-12-03 on this revision — **exit 1**:

| Section | Actual result |
| --- | --- |
| `foundation` | Separate checkpoint T491 (001 owns it) |
| `full_product` | **BLOCKED** |
| `guardrails` | 9/9 BLOCKED (GR1–GR9, owners §3) |
| `journeys` | J1–J5 all BLOCKED |
| `launch_checklist` | 35 items outstanding (incl. “All P0 requirements implemented and accepted”, both †drill items, legal/accounting sign-offs, published ToS/privacy, payment-gateway contract, WCAG audit, copy review, token-contrast real samples, trademark, domain) |
| `restore` | 8/8 BLOCKED (independent WORM test-X, approval replay after registry rollback, maintenance session isolation, restored session/factor denial, live worker fencing, roster reconciliation, controlled reopening, restore integration verification) |

**The production restore gate stays CLOSED** (001 constitution: verified restore only). Feature 002
engineering acceptance ([engineering.md](engineering.md), [quality.md](quality.md),
[checkpoint.md](checkpoint.md)) is deliberately reported **apart from** this cross-feature product
and external/release disposition: no 002 task grants launch authority.
