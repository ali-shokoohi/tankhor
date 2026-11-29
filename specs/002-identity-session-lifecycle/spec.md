# Feature Specification: End-user identity, shared session and account lifecycle

**Feature**: `002-identity-session-lifecycle` · **Created**: 2026-11-28 · **Status**: Draft

**Input**: Feature 002 Specify brief, implementation pack §10. Product authority: PRD E2, §§10–13; technical specification §3; decisions Q08–Q11. Priorities below are the PRD priorities.

## Clarifications

### Session 2026-11-28

- Q: After someone restores their account with an SMS code on one device, must their other devices sign in again before they can open the account? → A: Yes. The Feature 002 owner clarified that only the browser that verified the fresh SMS code is signed in. Restoration brings back the account and its content, but no pre-deletion session regains access, even if unexpired. Ordinary sign-in leaves other valid sessions untouched (FR-IDN-08/14).
- Q: Who may approve a lost-number change, and what does that approval allow (FR-IDN-10)? → A: The **Feature 002 owner** authorises one currently authorised, second-factor-authenticated Console admin to approve the specific change explicitly after reviewing the case and establishing entitlement to the existing account. No second admin is required. If ownership cannot be established, refuse. New-number possession, a case ID, an audit entry or an admin login alone is insufficient. Recheck staff authority at approval and attribute the action to the verified admin. The one-use approval covers only the reviewed case and reason, existing account and expected phone version, canonical replacement number and that specific fresh proof. Change the number on the same account, use up the approval and proof, and record who authorised it together or not at all. A stale, mismatched or reused approval or proof cannot change the account. The action cannot sign anyone in, create an account or merge accounts. The ordinary two-number path is unchanged.

## User Scenarios & Testing

### User Story 1 — Browse first, sign in at the chosen action (P0)

A guest can explore without identifying themselves. When they want to try, build or save something, they can prove ownership of their mobile number without having to find the item again. Mobile SMS is the sole sign-in method for this market (Q09).

**Independent test:** Start each action below as a guest. Complete sign-in on one visit and cancel on another. Compare the destination, selected items and action with the original choice.

| Given | When | Then | Source |
| --- | --- | --- | --- |
| A guest has selected a target item within a style | They press «یه تن بزن» and verify their number | They resume the try-on action on the same style, garment and target item, even for a free campaign. | AC-IDN-1; FR-IDN-05/06; P02 |
| A guest has picked a model in the public Studio ring | They cancel the sign-in requested to start building | The lobby reopens with that model still highlighted. If they sign in instead, they enter model style selection with that model’s styles preselected. | AC-IDN-2; FR-IDN-05/06; Q08, Q34 |
| A guest is previewing a sample project or choosing Create Project | They start a build | After sign-in, the sample opens in assembly with its styles and product images; Create Project opens Styles with an empty selection. Cancel returns to the same preview or lobby entry without starting a build. | FR-IDN-05/06; FR-LOB-09/11; P02, Q08 |
| A guest chooses Set aside, save photo or Saved | They encounter sign-in | Successful sign-in completes Set aside for that garment once, without a second tap or a duplicate. For other saves, resume the chosen save for the selected item, preserving any required consent: the first permanent photo save still requires consent and the AI-processing notice. Cancel sign-in returns to the preceding screen with the selection intact and nothing saved. | FR-IDN-05/06; FR-LIB-06, FR-TRY-11; P02, Q12 |
| A new number has requested a code but has never verified | The guest abandons, enters a wrong code or lets it expire | There is no account or sign-in. First successful verification creates one account; later verification of the same number opens it. | FR-IDN-01/02/03/04; U10, Q09 |
| One number has exhausted its code-request allowance | The guest requests another, including using a different supported spelling of the number | The request is refused with the wait time. | AC-IDN-6; FR-IDN-03/04; NFR-SEC-04 |

### User Story 2 — Move between surfaces as one person (P0)

A buyer can become a Studio user without signing in again or finding a different wallet. They can also use a second device without interrupting the first.

**Independent test:** Use two devices with the same account. Switch surfaces through the landing page, then sign out on one device and attempt a personal action on each.

1. **AC-IDN-3; FR-IDN-07; F13, U09:** Given a user signed in on Try It On, when they return to the landing page and choose Studio, they are already signed in. Account and wallet belong to that same user and show the same balance across surfaces.
2. **FR-IDN-07/08; F13, U09:** Given a second device signs in, the first remains signed in. When the user signs out in Studio on the first device, Try It On, Studio, account and wallet in that browser all require sign-in for personal access. The second device retains its session.
3. **FR-IDN-07; NFR-SEC-05, Q23:** Given only an end-user sign-in, when the user tries to enter the Owner Console, they get no Console access.

### User Story 3 — Understand deletion and recover in time (P0)

A user can decide whether to leave knowing exactly when recovery ends and what is at stake. Leaving must not discard work in progress or turn a token balance into a promise of cash.

**Independent test:** Use an account with a known nonzero balance. Compare cancellation, restoration before the displayed deadline, and expiry without restoration. The financial and content outcomes below are whole-product acceptance conditions; see ownership under Assumptions.

1. **AC-IDN-4; FR-IDN-12; Q11:** Given the default 30-day window and an account with 120 tokens, opening deletion confirmation shows the actual recovery end date and warns that the 120 tokens will be lost after it. Cancel leaves the account active. Only explicit confirmation starts deletion.
2. **AC-IDN-5; FR-IDN-13/14; F14, Q10:** Given deletion on day 1, when the user signs in with the same number and a valid SMS code on day 29, they get the same account, photos, results, projects, settings and wallet balance back. Results produced by jobs that finished during the window are available too.
3. **FR-IDN-12/14; FR-CON-32, OI8:** Given one user already pending with a 30-day deadline, when the owner publishes a 14-day window, that user's date stays unchanged and recovery on day 29 still works. A new requester after publication sees the 14-day deadline.
4. **FR-IDN-14/15; U29, Q11:** Given the displayed window has ended, same-number sign-in cannot restore the old account. Final deletion removes or anonymises personal data; financial history survives only in anonymised form. A pending top-up must be resolved and any verified credit applied before remaining tokens are forfeited. There is no IRR refund or cash-out.
5. **Two-browser restoration (FR-IDN-08/14; AC-IDN-5; Feature 002 owner clarification):** Given the same account is signed in on browsers A and B, confirm deletion and restore in A with a fresh SMS code before the displayed deadline. A can open the restored account. When B presents its unchanged, unexpired pre-deletion cookie, protected account access is denied. B regains access only after verifying a fresh SMS code; that sign-in leaves A signed in.

### User Story 4 — Manage identity separately from profiles (settings P0; phone change P1)

Users should be able to manage their account without becoming a seller or completing a buyer questionnaire. Changing a phone number must preserve the person's existing work without allowing someone else to take it over.

**Independent test:** With both profiles incomplete, open settings, switch language and appearance, and try changing the phone with one proof and then with both.

1. **FR-IDN-11; P14:** Given incomplete buyer and store profiles, when a user opens identity settings, language, theme, account information and privacy are available independently. Switching language or theme preserves their current input and selection.
2. **FR-IDN-10; P02:** Given the old number is available, proof of the new number alone does not change the account number. After verifying both, the new number opens the existing account. If the old number is lost, the user is directed to support; an assisted change must be attributable to a reviewed case.
3. **FR-IDN-10; 002 owner clarification:** Given fresh proof of the replacement number but no established entitlement to the original account, refuse the assisted change. With entitlement established and one authorised admin explicitly approving that change, the same account receives the new number once. If the attributed audit cannot be recorded, the original number remains and neither approval nor proof is spent.

### Edge Cases

- **Neither SMS arrives (FR-IDN-01/03/04; RK3):** Failure of the primary provider triggers automatic use of the second. If neither delivers, the user remains signed out, sees when they can resend, and can retry after the countdown or cancel without losing their selection. No fallback to a different sign-in method.
- **Verification boundaries (FR-IDN-03/04; NFR-SEC-04):** A used or expired code cannot sign anyone in. Repeated guesses hit the verification limit even if the code has not expired. Many different numbers requesting or verifying from one network origin are also subject to that origin’s limits.
- **Changed or recycled number (FR-IDN-02/10; E2, P02):** Changing a verified number during a try-on does not move or cancel the job; its result belongs to the same account. A reported carrier reassignment goes to support for an ownership review, not an automatic transfer of the previous holder’s account or wallet.
- **Two devices, one deletion (FR-IDN-07/08/12/14; §11.5):** Confirming deletion ends personal access through all existing sessions. Neither opening an old session nor requesting a code restores the account or changes its deadline. After restoration, all pre-deletion sessions remain invalid.
- **Processing Studio cards (FR-IDN-13/14; Q10):** Confirmation neither blocks on nor cancels unfinished cards. Keep each result as it finishes; recovery returns the project with its results, not a fresh empty project.
- **Unknown payment or unavailable balance (FR-IDN-12/15; E2, Q11):** An unresolved top-up is not spendable credit. Show only the actual current balance. If it cannot be established, explain that confirmation is unavailable and allow retry; never substitute zero. An unresolved payment at expiry must not be reported as settled or forfeited.

## Requirements

### Functional Requirements

| Source and priority | Required outcome |
| --- | --- |
| FR-IDN-01, Q09, U10 · P0 | Ask only for a mobile number followed by a six-digit SMS one-time code. Accept Iranian mobile numbers in national `09…` and international `+989…` form, with Persian or Latin digits. Equivalent spellings identify one number for sign-in, recovery and limits. |
| FR-IDN-02, P02 · P0 | Create an account only on first successful verification. Neither requesting nor resending a code creates an account; a returning user regains the existing one. |
| FR-IDN-03, AC-IDN-6, U10 · P0 | Distinguish invalid number, wrong code, expired code and too many attempts. Show the resend control and its countdown; refuse early resend and show how long a limited user must wait. |
| FR-IDN-04, NFR-SEC-04, RK3 · P0 | Codes must be short-lived and usable only once. Limit both sends and verification attempts per number and per network origin (IP). If the first SMS provider fails, try the second without user action; delivery failure must be visible to operations and alertable. |
| FR-IDN-05, Q08, §10.4 · P0 | Gallery, style detail, filters, search, Studio lobby, model ring and showcase previews remain public. Require sign-in for every try-on (paid or free), every personal save, and all three Studio build entries before style selection or build review. |
| FR-IDN-06, AC-IDN-1/2, P02 · P0 | Keep both the selected action and the place the user came from. On success resume that exact action with its choices; on cancel restore the previous screen and selection. Signing in is not consent to generate or spend. |
| FR-IDN-07/08, AC-IDN-3, F13, U09 · P0 | One end-user sign-in covers Try It On, Studio, account and wallet. Sign-out ends personal access across that browser. Other devices can stay signed in concurrently. The end-user session never authorises Console access. |
| FR-IDN-09, R65 · OUT | No device list, device-management screen or controls for managing other devices. |
| FR-IDN-10, P02 · P1 | Change phones only after verifying both numbers, or through an audited support process when the old number is lost. Keep the same account and its contents. |
| FR-IDN-11, P14 · P0 | Offer Persian (FA, right-to-left), English (EN, left-to-right), light/dark/system appearance, account information and privacy management. Keep identity, buyer profile and store details on separate screens. Neither profile blocks sign-in or return to the chosen action. Sign-in, errors, settings, confirmation and recovery must remain usable by keyboard and meet WCAG 2.2 AA in both languages. |
| FR-IDN-12, AC-IDN-4, Q11, OI8 · P0 | Before confirmation show the recovery end date under the published window (default 30 days; owner bounds 14–90), current wallet balance and explicit warning of forfeiture, without cash refund. Keep the deadline already shown to a pending user if a shorter window is published. |
| FR-IDN-13, Q10 · P0 | While deletion is pending, let running jobs finish normally and retain their results until final deletion or recovery. |
| FR-IDN-14, AC-IDN-5, F14 · P0 | Successful same-number verification within the promised window cancels pending deletion, restores the original account including its balance and completed work, and signs in only the verifying browser across the end-user surfaces. Each other browser must verify a fresh SMS code for personal access. Requesting a code, failing verification or cancelling sign-in leaves the account pending with the same deadline. |
| FR-IDN-15, U29, Q11, RK5 · P0 | After the window, end recovery and delete or anonymise identifying information. Keep financial history anonymised. Resolve pending payments and credit amounts due **before** forfeiting the remaining tokens. No cash-out or IRR refund. Final anonymisation must be auditable. |

**Measurement and privacy (E2; FR-IDN-01–06, FR-IDN-12–15; PRD §13):** Distinguish prompt shown, send, failure, completion and cancellation (`auth_prompt_shown`, `auth_code_sent`, `auth_code_failed`, `auth_completed`, `auth_cancelled`). Identify the originating action for prompts, completions and cancellations; distinguish new from returning accounts, provider on send and reason on failure. Distinguish confirmed deletion request, actual restoration and final deletion (`account_deletion_requested`, `account_restored`, `account_deleted_final`), with the balance at request. Record only outcomes that have occurred. Exclude phone numbers, codes, keys, personal photos or their locations, body measurements and payment card data from analytics and logs.

### Key Entities

- **Account:** The person’s shared identity, verified mobile number and preferences. It can be active, pending deletion or finally deleted. Admin blocking and permanent deactivation are separate from voluntary deletion (§11.5).
- **Sign-in attempt and origin:** The number being verified, time-limited code, requested action, selected items and previous location. A request is neither an account nor a session.
- **End-user session:** A browser’s signed-in access to one account across personal surfaces. More than one device can have such access.
- **Deletion request:** The person’s confirmed choice, promised recovery deadline and balance disclosed at request. The amount eventually forfeited depends on the actual remaining balance after settlement.

## Success Criteria

### Measurable Outcomes

| ID | Acceptance measure |
| --- | --- |
| SC-01 | Across the public screens and personal actions listed in FR-IDN-05, **zero** browsing screens demand sign-in and **zero** personal actions proceed as a guest, including free try-on. |
| SC-02 | For **100%** of the try-on, personal save, ring, sample and Create Project journeys, exercise both success and cancel. Users never have to reselect their garment, target, model, sample or save item (FR-IDN-06; AC-IDN-1/2). |
| SC-03 | Both prefixes crossed with both digit sets lead to **one** account. No account before verification; no accepted expired or reused code. Exceeding each send/verify limit for either number or origin produces a refusal and wait time. With provider one down and provider two available, a user receives a usable code with **zero** extra requests (FR-IDN-01–04; AC-IDN-6; RK3). |
| SC-04 | One sign-in opens all **four** personal surfaces in the browser, with **zero** extra sign-ins and no Console access. Across two devices, signing in on the second leaves the first active; signing out on the first leaves no personal access there (FR-IDN-07/08; AC-IDN-3). |
| SC-05 | In both languages and all three appearance settings a user can reach account and privacy settings with **zero** mandatory profile fields. No phone change with only new-number proof outside a reviewed support case (FR-IDN-10/11). |
| SC-06 | With 120 tokens, the default confirmation gives the end date and the exact 120-token warning. With an unavailable balance, **zero** confirmations use a guessed amount. With a shortened window, **zero** already-pending deadlines move earlier (FR-IDN-12; AC-IDN-4; OI8). |
| SC-07 | In the day-29 recovery case, comparison finds **zero** missing account details, photos, results, projects or tokens, including work completed while pending. After expiry, **zero** successful restorations. Whole-product finalisation leaves **zero** identifiable personal records, preserves anonymised financial history and forfeits only after all pending payments are resolved and due credits applied (FR-IDN-13–15; AC-IDN-5; Q10/11). |

## Assumptions

- **002 owns** phone verification and support-change safeguards, personal-action gates and return context, shared end-user sessions, identity settings, deletion consent, the promised deadline, restoration eligibility and final removal or anonymisation of identity data. Its confirmation depends on the wallet’s actual balance. The 120 tokens in AC-IDN-4 are an example, never a default.
- **Cross-feature proof:** Try It On and Studio must demonstrate the return journeys on their real screens. Generation, media and project features must prove running work finishes, retained content is available on restore and identifying content is removed or anonymised at final deletion. **003 owns** balance accuracy, pending-payment resolution and credit, anonymised financial history and final forfeiture. A warning, an expired deadline or removal of identity information in 002 is not evidence that any financial operation occurred.
- **Explicit exclusions:** No email, passwords, alternate identity linking (Q09) or device-management UI (FR-IDN-09, OUT). Console access and owner publication controls belong to 001. Buyer/store profile content belongs to 008/012; notifications beyond in-page deletion messages belong to 013. Wallet mechanics, settlements and forfeiture accounting belong to 003.
- **Policy and release gates:** Evaluate expiry, countdown and throttling against the applicable security limits; the brief sets no exact durations or quotas. Q11 is the selected product policy; legal review before beta remains open (RK5). A pending legal sign-off is not permission to offer a different refund policy.
