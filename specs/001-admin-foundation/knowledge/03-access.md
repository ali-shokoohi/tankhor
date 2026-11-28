# Phase 3 · establish access, not just identity

Primary references below point to the [access skill][access], its workflow sections, or the owning runbook. For the later restore-only exception (maintenance completion leaves the target deactivated and issues no session), see [restore](../../../.opencode/skills/tankhor-restore/SKILL.md). It does not replace any ordinary enrollment requirement.

| Tasks | What the engineer needs to distinguish | Primary guide |
|---|---|---|
| T105–T108 | Finite, non-disableable security policy is operator configuration; record only allowlisted audit data and redact secret types. | [Domain decisions][domain] |
| T109–T114 | Administrator eligibility/epoch, credential revision/revocation and full-session expiry are independent checks. A formerly active target must not regain old authority on restoration of eligibility. | [Domain decisions][domain] |
| T115–T118 | Browser/session/purpose bind one-use pending state; superseding an OTP cannot refresh its failed-attempt budget. Verify boundaries using an explicit clock. | [Domain decisions][domain] |
| T119–T126 | Mock and contract the append-only audit and protected admin repositories before implementing their fakes in the common store. | [Ports][ports] |
| T127–T134 | Credential compare-and-set and opaque session/pending-state consumption must roll back together; do not mint full authority in a repository. | [Persistence][storage] |
| T135–T142 | Challenge state is digest-only, rate buckets independently keyed by subject and origin. Provider or challenge switching must not avoid throttles. | [OTP][otp] |
| T143–T150 | One authenticator port covers crypto; one sender port has two real providers. Controlled vectors cannot accept arbitrary proof, and SMS acceptance is not identity verification. | [OTP][otp] |
| T151–T156 | Separate generic request acknowledgement and submission/failover from one-use primary verification and restricted proof. See current durable delivery implementation, not the early synchronous call order. | [OTP][otp] |
| T157–T162 | Sign-in needs current primary proof plus either verified passkey assertion or a fresh accepted TOTP step. Audit and full session commit together. | [Factors][factors] |
| T163–T168 | Begin registration checks primary plus protected enrollment authority. Finish checks attestation, exact ceremony and current target; grant alone cannot register a credential. | [Factors][factors] |
| T169–T174 | Begin presents authenticated provisioning material once, no-store; finish verifies possession and persists the matched step, so replay cannot sign in. | [Factors][factors] |
| T175–T180 | Invitation is another-admin authorization, not a bearer invitation or session. List the bounded current roster without disclosing private contact material. | [Factors][factors] |
| T181–T189 | Recovery advances the target epoch and revokes all old access atomically; authorization checks need current eligibility. Ordinary sign-out revokes just the current session. | [Factors][factors] |
| T190–T198 | CSRF/browser form state is not a capability to enroll; bootstrap requires empty roster and operator authority. Enrollment view must independently authorize the restricted target. | [Access][access] |
| T199–T204 | Validate actual schema FKs and role boundaries; check audit append-only rules with runtime SQL and the shared real contract. | [PostgreSQL][pg] |
| T205–T214 | Drive real admin, credential, session, challenge and rate-limit adapters with their original contracts, restricted transactions and checked metadata. | [Persistence][storage] |
| T215–T224 | AAD binds envelopes to exact contexts; random capabilities and OTP digests serve different purposes. TOTP and WebAuthn are internal components; the aggregate authenticator is the real port runner. | [Precision diagnosis][precision] |
| T225–T229 | Test Kavenegar and SMS.ir protocol shape and sanitized failure on local receivers, then assemble the real SQL/crypto/SMS harness. Never test by sending a live message. | [OTP][otp] |
| T230–T233 | Synchronize competing consumers and recovery/login races. Verify one committed effect through a fresh reader and no access on audit failure. | [Access][access] |
| T234–T239 | Sign-in page → generic OTP request → verified primary only. Check CSRF, origin, safe redirect and restricted cookie; do not infer a full session from a 303. | [HTTP boundary][forms] |
| T240–T247 | HTML must escape WebAuthn public options; local script encodes binary data. Typed server verification and TOTP fallback remain authoritative. | [HTTP boundary][forms] |
| T248–T253 | Protected list, invitation and another-admin recovery are not public actions; bind the target, verify CSRF and reject self-recovery in the service. | [HTTP boundary][forms] |
| T254–T263 | Protect both GET enrollment and each POST begin/finish. Registration uses `create`, assertion uses `get`; do not redisplay a TOTP secret on GET/refresh. | [HTTP boundary][forms] |
| T264–T269 | Sign-out invalidates the current cookie; production docs/assets/schema require a current admin. No-JS TOTP/no-htmx is a full-page path, not weaker authentication. | [HTTP boundary][forms] |
| T270–T274 | Compose one backend, provision through protected CLI input, verify actual executable and current test inventory; distinguish the delivered access checkpoint from future settings work. | [US1 completion](../../../T274-COMPLETION-REPORT.md) |

[access]: ../../../.opencode/skills/tankhor-access/SKILL.md
[domain]: ../../../.opencode/skills/tankhor-access/SKILL.md#domain-decisions
[storage]: ../../../.opencode/skills/tankhor-access/SKILL.md#ports-and-durable-storage
[otp]: ../../../.opencode/skills/tankhor-access/SKILL.md#otp-intake-and-providers
[factors]: ../../../.opencode/skills/tankhor-access/SKILL.md#factor-enrollment-and-recovery-services
[precision]: ../../../.opencode/skills/tankhor-access/SKILL.md#precision-incident-finish-returns-401-after-successful-begin
[forms]: ../../../.opencode/skills/tankhor-access/SKILL.md#forms-guard-and-composition
[ports]: ../../../.opencode/skills/tankhor-ports/SKILL.md
[pg]: ../../../.opencode/skills/tankhor-postgres/SKILL.md
