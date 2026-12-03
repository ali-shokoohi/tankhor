# Feature Specification: Wallet, IRR payments and token ledger

**Feature directory**: `specs/003-wallet-payments-ledger` · **Branch**: `main`

**Created**: 2026-12-03 · **Status**: Draft

**Input**: [003 — Wallet, payments and token ledger, Specify](../../docs/tankhor-rust-implementation-pack.md#003--wallet-payments-and-token-ledger). Users buy tokens with Iranian rials (IRR) and spend tokens on confirmed work. A user must be able to explain every change in their balance; finance must be able to distinguish money received from value earned.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Buy tokens once and resume my request (Priority: P1)

A user short of tokens can top up from either Try It On or Studio without losing their work or accidentally buying twice.

**Why this priority**: A paid user must receive the tokens even if they never return from the gateway.

**Independent test**: Follow a pack purchase and a custom purchase from offer to wallet history; compare the IRR paid, tokens credited and remaining confirmation step.

**Acceptance scenarios**:

1. **Shared top-up (U20)**: Given an account with an unfinished selection, when the user chooses a pack or a permitted custom amount, they see the IRR payable and tokens to receive separately. A bulk tier changes the purchase offer; selecting more generation units earns no discount. After a verified purchase, either surface shows the same increased balance.
2. **AC-WAL-1 / GR2 — duplicate callbacks**: Given one order for 40 tokens, when two gateway callbacks arrive and an automatic reconciliation verifies the same success concurrently, history shows one IRR purchase and exactly one +40-token credit. A redirect or callback claiming success before verification leaves the balance unchanged.
3. **AC-WAL-2 — browser closes after payment**: Given the user paid but closed the browser before redirect, when automatic verification finds the payment succeeded, the wallet is credited once without the user returning or contacting support. On the next visit, history shows the verified purchase and linked credit.
4. **Unknown result**: Given the gateway cannot yet confirm the outcome, the user sees “payment status unknown” and that it will be checked automatically. There is no credit and no invitation to pay again. Repeated checks continue without user action; verified failure ends with no credit, verified success with one credit.
5. **Resume, don't confirm**: Given a user left a specific try-on request or Studio assembly to top up, when they return, they find that same selection and its valid inputs intact. No unit starts and no tokens are spent until they explicitly confirm the garment and current price.
6. **Read my history (P26)**: A user who cancels one order and later completes another can distinguish the cancelled purchase (no credit) from the verified IRR payment and its token credit. For each movement they can identify when it happened, its amount and unit, its status and what it relates to. Another account cannot see this history, and neither user sees confidential provider costs or keys.

### User Story 2 - Pay the agreed price for each unit (Priority: P1)

A user can tell what one try-on request or one Studio card will cost and can match each charge or return to that unit.

**Why this priority**: Every generation feature depends on an agreed charge that can neither be duplicated nor separated from the work it buys.

**Independent test**: Compare confirmed units, their agreed prices and wallet history before and after competing confirmations and reported unit outcomes. No generated media is needed to judge the wallet result.

**Acceptance scenarios**:

1. **GR1 — double confirmation**: Given one 12-token unit and 20 tokens, when the user taps confirm twice, one unit is accepted for generation, one debit of 12 is recorded and 8 remain. If the unit cannot be accepted, neither the unit nor its debit stands.
2. **Competing spends**: Given 20 tokens, when two *different* 15-token units are confirmed simultaneously, only one can be accepted. The other is refused for insufficient funds; one debit and 5 remaining tokens are visible.
3. **AC-WAL-3 / U24 — blocked wallet**: Given a blocked account with 50 tokens, when it tries to confirm a try-on, spend is refused, no paid unit is accepted and the balance remains 50.
4. **Stale price**: Given a card displayed at 12 tokens (10 base + 2 premium), when a published change raises the premium to 3 before confirmation, the old confirmation spends nothing. The user sees the new breakdown and total of 13 and must confirm again. A card already confirmed at 12 still shows its original version, breakdown and charge.
5. **GR3 — final failure**: Given two charged cards costing 12 and 15 tokens, when the first succeeds and the second fails on its third and final attempt, retries have added no charges. Final failure and the exact 15-token return take effect together. History shows one return even if failure is reported twice; the user sees “returned” only once it is recorded. The successful card keeps its 12-token charge. The same rule returns the whole charge for one failed try-on.
6. **Successful but unwanted**: Given a successful output the user disputes, the complaint creates no unit return. Support can review it case by case; any goodwill credit appears as a separate, attributable adjustment. The original charge remains visible.

### User Story 3 - Know what happens to my tokens at deletion (Priority: P1)

Before confirming deletion, a user can see what they stand to lose. Finance can later account for every token, including one paid for before deletion but verified afterwards.

**Why this priority**: Mistaking an unavailable balance for zero or forfeiting too early would make the disclosure misleading and the settlement wrong.

**Independent test**: Start with an actual wallet balance of 120 tokens. Compare the disclosure, wallet identity, ordered financial history and settlement outcome in the following separate cases. The 120-token disclosure example in feature 002 is not evidence of any of these financial outcomes.

**Acceptance scenarios**:

1. **Review**: With 120 tokens, deletion review shows 120 tokens, the 30-day recovery window and an explicit warning that the actual remaining tokens will be forfeited at final deletion, without cash-out or IRR refund. If the authoritative balance is unavailable, review offers retry and cannot be confirmed; it never shows a fallback zero. If the disclosed terms or balance change, the user must review and confirm the updated disclosure.
2. **Day-29 restoration**: Given a pending deletion and a wallet holding 120 tokens, when the user restores through fresh same-number verification on day 29, they regain the same account, same wallet and actual balance (120 if unchanged). No replacement wallet or forfeiture appears, including when the old deletion request is processed again.
3. **Unknown at expiry**: Given 120 tokens and an unresolved top-up for 40 more, when the 30-day recovery window expires, recovery still closes and anonymization proceeds. Finance can find the deletion request's non-personal settlement reference and its durable “awaiting payment resolution” disposition. While verification remains unknown, even repeated processing posts neither credit nor forfeiture.
4. **Later success**: From case 3, with no other movements, verified success first adds 40 tokens to the original 120. Only then is the actual balance of 160 forfeited in one distinct event, leaving zero. Repeated callbacks, verification and deletion processing find the same credit, forfeiture and completed disposition; they do not repeat them.
5. **Later failure**: From case 3, verified failure posts no credit. Only the 120 remaining tokens are forfeited, once; repeating settlement still shows one forfeiture and zero remaining. In both terminal cases, finance can retrieve the same request's disposition and supporting anonymized history and receipts. No personal identity is restored, no recovery deadline changes and no cash moves back to the user.

### User Story 4 - Control prices and explain the books (Priority: P1)

A finance operator can publish prices, trace a discrepancy to its cause and explain the difference between a purchase, earned revenue and tokens still owed to users.

**Why this priority**: When balances disagree, finance needs evidence and the ability to stop further spend on affected wallets.

**Independent test**: Use a draft price change, a settled purchase, a disputed charge and a deliberately mismatched balance. Compare the Console's approval history, wallet events and daily reconciliation results.

**Acceptance scenarios**:

1. **Publish a price**: A pack, tier, custom purchase limit or unit-price change in draft can be previewed without changing live offers or balances. Approval alone does not change the price on sale. After publication, new offers use the published version; confirmed units retain their original prices even when an old offer is retired.
2. **Reasoned adjustment (U24)**: An authorized operator proposing a goodwill credit must give a reason and confirm the approved adjustment. Without the reason or confirmation there is no event; repeating the same confirmed adjustment creates no duplicate. A subtraction exceeding the balance is refused. A correction identifies the actor and reason and leaves the original event intact.
3. **GR4 — reconciliation drift**: If the nightly check finds a wallet showing 50 tokens but its events total 45, finance sees the affected wallet, both amounts and the discrepancy. An incident is raised and that wallet is frozen against new spend. No past entry is rewritten to make the figures agree. A gateway settlement without a matching verified payment is separately visible for reconciliation; the mismatch alone does not authorize a credit.
4. **Read the period report**: A verified purchase counts as IRR cash in. If its tokens are still held at period end, their value is unspent liability; buying them earns no revenue. Spending tokens moves their value into recognized revenue, net of returns. Forfeiture removes value from liability and is shown separately from ordinary spend. Finance can trace the amounts to their underlying payments and events.

### Edge Cases

- **Late contradiction**: If the user previously saw “failed” but the gateway later signals success, check the original payment with the gateway. Only verified success corrects its reported outcome and credits the original order once. Do not require another purchase. (FR-WAL-04–06; L4; RK4)
- **Missing debit**: A failure report for a unit whose charge was never recorded cannot produce a token return. Repeated reports of success or failure cannot change the amount originally agreed. (FR-WAL-09/14; L5–L7; Q29)
- **Withdrawn version**: Removing a version from sale cannot erase a confirmed unit's itemized price or change the basis of a later return. (FR-WAL-14; Q36)

## Requirements *(mandatory)*

### Functional Requirements

Each row names its governing source and the journey where its outcome can be checked. WAL and CON refer to the [PRD](../../docs/tankhor-prd.md); P, U and L references are from the [technical specification](../../docs/tankhor-technical-spec.md); Q references identify [approved decisions](../../docs/tankhor-decisions-qa.md).

| Source | Required behavior | Acceptance |
| --- | --- | --- |
| FR-WAL-01, FR-WAL-02, FR-WAL-03; P25, U20; R68 | One wallet per account serves Try It On and Studio. Offer preset packs and custom top-ups within published bounds through the domestic gateway. Label IRR payable or paid and tokens offered or credited separately, with units everywhere. Discounts apply only at published bulk-purchase tiers. | Story 1.1–2; 4.1 |
| FR-WAL-04, FR-WAL-05, FR-WAL-06; PRD §11.2; L4, GR2, RK4 | Show created, succeeded, failed, cancelled and unknown distinctly. Created, failed and cancelled orders add nothing. Unknown means no definitive result: leave balance unchanged, explain the pending check and repeatedly verify without a user retry or a prompt to buy again. Credit a payment exactly once on server-side gateway verification of success, irrespective of how often or in what order notices arrive. | Story 1.2–4; late contradiction |
| FR-WAL-07; P25, R66; PRD §10.3 | Preserve the exact originating request, project or assembly and its valid inputs across top-up. Returning or gaining enough funds does not authorize generation or spend. | Story 1.5; 2.4 |
| FR-WAL-08, FR-WAL-12, FR-WAL-13; P26; Q11 | Show users only their own financial history: IRR purchases, token credits, debits, returns, adjustments and forfeitures, each with time, amount with unit, status and related payment, request, card or settlement reference. Keep IRR separate from tokens; never expose provider costs, keys or other accounts. A token return is not an IRR refund; there is no cash-out. | Stories 1–3; compare own history and another account's access |
| FR-WAL-08, FR-WAL-10; PRD §12.6; L1–L3 | A wallet's balance is the sum of its immutable events and cannot go negative. A correction adds a compensating event with actor and reason, never an edit or erasure. Concurrent use and downward adjustments obey the same limit. | Stories 2.2; 4.2–3 |
| FR-WAL-09, FR-WAL-11; L5, L6, L8; GR1; U24 | Spend only on explicit confirmation. Record the charge and accept its unit for generation together: neither may stand alone. One confirmed unit has at most one debit and one matching return. Blocking an account preserves its balance and refuses new spend. | Story 2.1–3; missing debit |
| FR-WAL-14; PRD §10.3, R66; §6 quote snapshot; Q36 | Before every confirmation show the current cost (per card and total for Studio). Retain the confirmed version, output-type base, style premium and all add-ons for each unit, including zero components. A price change before confirmation requires a fresh agreement; one after confirmation cannot reprice the unit. | Stories 1.5; 2.4; withdrawn version |
| FR-WAL-09, FR-WAL-12; P26, L5–L7, GR3; Q13, Q29 | Internal attempts (at most three total per unit) never recharge. Final failure without usable output immediately records the failure and returns exactly the unit's debit once. Announce “returned” only after recording it. Never post a failure return for a successful unit; a discretionary goodwill adjustment needs separate support review. | Story 2.5–6; missing debit |
| Q11; FR-IDN-12–15, FR-WAL-08/12; RK5; [002 handoff §1](../002-identity-session-lifecycle/evidence/handoffs.md#1-feature-003--wallet-primary-financial-dependency) | Supply the authoritative deletion balance or explicit unavailability. Respect restoration within the window. At final deletion resolve outstanding payments, credit every verified success once, then forfeit the actual remaining tokens once as forfeiture, separately from spend. While any payment is unknown keep settlement pending. Preserve a durable request-specific disposition and financial references across anonymization and reprocessing, without restoring identity or extending recovery. | Story 3.1–5 |
| FR-CON-27; P36, L9; Q36 | Manage packs, custom-amount bounds, bulk tiers, base prices for try-on, Studio image and Studio video, recolour add-on and per-style premiums as versions through 001's draft → approve → publish workflow. Simulations never write real events. | Stories 2.4; 4.1 |
| FR-CON-22; P36, U24, L2–L3; Q13 | Permit only authorized, reasoned, approved and confirmed balance adjustments. Record each as a separate, attributable event; preserve the original history. | Stories 2.6; 4.2 |
| FR-CON-27; P36; PRD §§5.3, 12.6; GR1–GR4, RK4 | Finance can inspect payments, token movements, returns, adjustments, forfeitures, the unknown-payment queue and daily reconciliation status. Nightly compare payments to gateway settlements and carried wallet balances to event totals. Treat double debits as incidents: freeze the affected flow and reconcile. Reconcile duplicate credits with the gateway; record any missing due return. Alert and freeze affected wallets on balance drift. | Stories 1.2–4; 2.1, 2.5; 4.3 |
| FR-CON-27; PRD §5.5; Q24, Q11, RK5–RK6 | For the chosen period distinguish verified IRR cash in, recognized value at token spend on charged units less returns, value of unspent tokens at period end and value forfeited out of liability. Do not count purchase as earnings or forfeiture as unit revenue. | Story 4.4 |

### Key Entities

- **Account wallet and event**: One account's spendable tokens and the permanent record explaining each movement.
- **Payment order**: One intended exchange of a stated IRR amount for a stated token quantity, with a status and a link to any verified credit.
- **Confirmed unit and quote**: One try-on request or Studio card and the itemized price its user agreed to; the common reference for the charge and any failure return.
- **Published price or pack**: The approved terms in force for new offers, distinct from terms already accepted.
- **Deletion settlement**: The non-personal record of what remains unresolved or was finally credited and forfeited for one deletion request.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001 — Payment completion** (AC-WAL-1/2; GR2): Every top-up reaches a terminal result; unknown payments resolve without user action once the gateway gives a definitive answer. Every verified success has exactly one linked credit in history, including after browser closure; other outcomes have none.
- **SC-002 — Financial integrity** (GR1–GR4; L1–L9): Under automated checks varying the order and overlap of callbacks, confirmations, retries, returns and forfeitures, including randomized orderings, expect zero double debits, zero double payment credits, zero finally failed charged units missing their return and zero wallets whose balance differs from the event sum. A deliberately introduced discrepancy must trigger Story 4.3. AC-WAL-3 must leave all 50 tokens intact.
- **SC-003 — Price agreement** (FR-WAL-07/14; Q36): 100% of confirmed units carry the full agreed breakdown and version. Zero stale confirmations or top-up returns alone start paid work.
- **SC-004 — Settlement** (Q11; 002 handoff): For each branch in Story 3, the user or finance operator can identify the disclosed balance and the resulting disposition. Replaying a settled request produces zero additional credits or forfeitures.
- **SC-005 — Operational observation** (GR4; 003 Specify): Finance observes **14 consecutive days of zero reconciliation drift in beta**. This requires actual daily beta results; passing automated checks cannot satisfy it.

## Assumptions

- **Evidence boundary**: 001 supplies Console publication and access controls. 002 supplies account identity, disclosure and reconfirmation behavior, restoration deadlines, anonymization and the non-personal settlement handoff. Its isolated balance example proves disclosure shape only. 003 owes the actual wallet, history and settlement evidence, including the handoff cases `deletion_restore_preserves_real_wallet_on_day_29` and `deletion_unknown_payment_credits_once_before_forfeit_and_anonymises_history`.
- **Downstream journeys**: 003 can demonstrate the financial result for a given confirmation or unit outcome, and the origin and confirmation state on return from top-up. Feature 005 owns actual generation, retries and terminal output outcomes; 007 and 010 own real buyer and Studio selection, return-to-request and confirmation journeys. Wallet acceptance alone cannot establish those end-to-end journeys. Sign-in (002), reporting dashboards beyond finance views (013) and paid Share billing (012, off) are outside this feature.
- **External gates**: Q11 forfeiture is subject to pending legal review (RK5) and Q24 spend-based recognition to pending accounting review (RK6), both before closed beta. Neither specification review nor wallet acceptance grants either sign-off.
