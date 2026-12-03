---
name: tankhor-identity-lifecycle
description: Diagnose Tankhor end-user OTP, browser sessions, account recovery and phone changes. Use when a journey crosses into staff approval or when a loopback submission, redirect or audit row is being used to claim a stronger outcome.
---

# Trace an identity change from proof to commit

Start with the [002 lifecycle contract](../../../specs/002-identity-session-lifecycle/contracts/lifecycle.md), [HTML contract](../../../specs/002-identity-session-lifecycle/contracts/web.md) and the current ledger task. Identify **who is acting, what they have proved, and what may change in this transaction**. The customer, the claimant who lost a number, and the Console reviewer may all use the same host. Give each a separate browser context or HTTP cookie jar. Keep signed-in target-account setup separate from the claimant's actions.

## When the code doesn't arrive at the fixture

| Request | Who submits the SMS? | What the response establishes |
| --- | --- | --- |
| End-user sign-in or change-purpose send | [Identity RequestOtp](../../../crates/identity/src/application/request_otp.rs) reserves the dispatch in a transaction, then submits after known commit. | A rendered code-entry form permits a verification attempt. Even an accepted submission does not establish receipt or possession. |
| Console sign-in or primary enrollment verification | [RequestAdminOtp](../../../crates/admin/src/application/request_admin_otp.rs) handles intake; [process_one](../../../crates/admin/src/application/otp_delivery.rs) runs in the application worker and handles delivery. | A 303 to verify-code is deliberately generic across eligible, absent and throttled subjects. Following it to a 200 only proves that the form rendered. |

**Worked diagnosis: the two end-user messages arrived; the staff message did not.** Before changing templates, provider URLs or authentication policy, inspect the *processes* the fixture started. A Python thread named `worker` that runs `receiver.serve_forever` is the HTTP listener, not the Tankhor worker. Compare the fixture with [the real browser launcher](../../../e2e/backend.ts): it provisions a disposable admin, starts the app binary with `worker`, and starts `serve` separately. Both processes must use the same case database, restricted runtime role, keys, security policy and loopback receivers. The worker must remain alive while the staff ceremony runs. Shut down and reap both children and the receiver on success **and** on setup failure. This source comparison explains a missing prerequisite; only another execution can show whether fixing it completes the journey.

For a safe diagnostic, count new submissions for the expected audience, provider and step. Wait with a bounded timeout for a **new** capture after requesting the code. Keep the exact six digits, including leading zeros, in memory only and type them into the delivered form. Report `Console request-code: 303; worker started: no; new primary submissions: 0`. Never print the receiver body, full provider path (it can contain a key), captured-message list, phone, challenge, cookie, TOTP URI or database URL. Check failure paths too: a subprocess exception that echoes argv can disclose a credential-bearing URL. Do not rerun a diagnostic that still prints those values.

**Do not copy the Console failover policy into identity.** For the end-user path, `Accepted` stops; `Rejected` or `Unavailable` permits one secondary submission before expiry; `Unknown` stops automatic dispatch and still permits entry. A secondary attempt uses the same recipient, code, expiry and verification budget. A duplicate operation is not a resend. The [US1 browser witness](../../../specs/002-identity-session-lifecycle/evidence/us1.md) checks one primary 5xx, one SMS.ir JSON submission, entry of **that payload's** code, and a protected account read. That is loopback evidence; carrier latency and delivery remain external. For Console-specific dispositions and factor enrollment use [tankhor-access](../tankhor-access/SKILL.md).

## Phone changes: observe three different states

1. **Proof.** For an ordinary change, issue a challenge for each number, type each captured code, and keep the same browser/tab binding and change scope across the two forms. Use distinct send-operation IDs for the two provider submissions. For a lost number, use a reviewed-replacement challenge: the claimant can prove the replacement number without the lost-number credential or a customer session. Observe one fresh unused proof; issuance or verification alone leaves the account, approval count and session count unchanged.
2. **Approval.** Use an independently authenticated Console context. In the real fixture, [the existing enrollment journey](../../../e2e/accessibility.spec.ts) obtains an addition-purpose primary proof, completes factor enrollment, and signs in afresh. Use the delivered forms, their CSRF tokens and same-origin checks. Reauthorize against the current staff session at the approval mutation and derive the actor there. Require an explicit review establishing entitlement. A reason string, case reference, posted actor, customer cookie, or replacement proof alone cannot establish that decision. Observe one unused server-held approval bound to case **and reason**, account, current phone version, canonical replacement and the specific fresh proof. The original lookup and proof must still be intact.
3. **Rebind.** Recheck those bindings, freshness, account state/version and competing number claim in the write transaction. Require the *same proof*, even if another fresh proof exists for the same number. The number change, both one-use consumptions and the audit attributed to the approving actor commit together. Observe the old lookup missing, the new lookup resolving to the original ID, one version advance, one attributed event, and no new customer session. A success message or an approval row alone does not prove this.

**Failure witness:** inject audit-append failure *after* staging the spends and rebind. Observe the committed state from another restricted connection: original number/version, unused approval, unused proof, and no committed event. Retry once, then check exactly one successful transfer. The [T076 record](../../../specs/002-identity-session-lifecycle/evidence/t076-assisted-rebind.md) separates ordered mock calls, fake rollback, and independent PostgreSQL observation. None substitutes for submitting the real staff form.

## Preserve the browser evidence

- Submit the form from the **previous response**, including its hidden CSRF and flow fields. A new GET starts a new tab or discards the accumulated challenges. Keep the tab stable when a phone is sealed to that binding. For a wrong code, check both the error and whether the next valid submission still uses the original ceremony. Never reconstruct a bearer or seed a proof to move the test forward.
- A fresh account uses stored Persian preferences. On settings, verify initial `fa`/`rtl`, explicitly save English and verify `en`/`ltr` on the next read. Check the saved theme and unsaved input separately. A test harness configured with English labels is not a stored account preference. Exercise full-page and HX responses; a successful POST is insufficient if the next rendered page lost the input.
- **Sign-out versus recovery:** in ordinary sign-in, browser B gaining a session leaves A authorized; A signing out revokes only A. In recovery, establish A and B on the same account first. On day 29 A restores via fresh same-number verification; B sends the byte-unchanged, still-unexpired cookie that previously worked and is denied. Check equality privately; clearing B's cookie only proves anonymous access is denied. Compare the distinct [sign-out](../../../specs/002-identity-session-lifecycle/evidence/us2.md) and [restore](../../../specs/002-identity-session-lifecycle/evidence/us3.md) witnesses.
- An unavailable wallet balance keeps deletion confirmation unavailable without revoking sessions. A 120-token test quote exercises the wording and accepted deadline only. Real verified credit, settlement, forfeiture and anonymised history need the wallet owner's evidence. Do not infer them from identity erasure or an event dispatch.

## Choose the narrow driver

Commands below are examples for **authorized** work, from the repository root on the pinned toolchain. Preserve the existing build target and private fixture setup. For real integration use the [fixture prerequisites](../../../specs/002-identity-session-lifecycle/quickstart.md); keep any required operator interpreter in the fixture environment, never in production configuration.

```sh
export CARGO_NET_OFFLINE=true SQLX_OFFLINE=true
cargo nextest run --locked -p web --features admin/mocks --test identity_settings_http
env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL cargo nextest run --locked --profile integration -p app --features dev-fakes --test integration_identity_phone_http --no-fail-fast
env -u DATABASE_URL -u TANKHOR_MIGRATION_DATABASE_URL cargo nextest run --locked --profile integration -p infra-postgres --test integration_identity_phone
```

Record the checkout plus worktree, command, selected/executed counts, exit and **first unmet assertion**. A missing required feature, migration refusal or worker that never started is setup evidence. Reaching a missing route after verified sign-in is an executed route failure; later assertions in that test have not run. A green in-process router test and green restricted-DB tests still leave the composed HTTP journey open until its own assertions pass. For an unfiltered checkpoint remove focused selectors and use the [quality skill](../tankhor-quality-release/SKILL.md) with the current feature's gates.
