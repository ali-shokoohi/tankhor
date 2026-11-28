# Phases 4–6: prepare a change, publish it, explain its history

Read the three tables in order. The first column uses the **accepted task IDs** in [tasks.md](../tasks.md), not the older renumbering tables. Adjacent drivers and implementations share a row when they establish the same lesson. Counts below are historical observations, not tests run for this document.

Operational references: [Safe changes][safe] for a proposed or blocked change; [Audit][audit] for investigating a committed action. Policy comes from [US2–US4 and the initial settings](../spec.md), [the data model](../data-model.md), [application contracts](../contracts/application-ports.md) and [HTTP contracts](../contracts/http-ui.md). [The test plan](../contracts/test-plan.md) distinguishes domain, mock, fake, SQL and HTTP evidence.

## Phase 4 · US2 — Prepare settings without changing live state

| Tasks | Lesson | Skill or evidence |
| --- | --- | --- |
| T275–T276 | Nine integer defaults and their inclusive finite ranges are separate facts. Validate kind, overflow and endpoints; expose stable key, FA/EN labels, unit and live-version identity. | [Exact registry](../data-model.md#2-exact-initial-registry) |
| T277–T278 | The tenth setting is a typed set, initially all four formats. JPEG is mandatory; a nonempty set containing an unknown format is still invalid. | [Format policy](../../../crates/admin/src/domain/formats.rs) |
| T279–T280 | Six canonical flag definitions seed OFF. Reading a boolean and its version says nothing about capability delivery. | [Registry](../data-model.md#2-exact-initial-registry) |
| T281–T282 | Exactly one typed subject per immutable revision; edits compare and swap the head. Resolve unique future local times using an explicit Clock; reject gaps, overlaps and naive JSON times. | [ScheduledTime](../../../crates/admin/src/domain/scheduled_time.rs); [later rule-source change](../evidence/t467-timezone/README.md) |
| T283–T284 | Hash canonical typed content and reviewed timing (UTC instant and display zone). A digest supports comparison; it is not the revision's primary key. | [Revision digest](../../../crates/admin/src/domain/change_hash.rs) |
| T285–T286 | A preview records exact revision/subject/baseline, source, policy, observation time and typed known/unknown evidence. A report is not an executor. | [Impact contract][impact] |
| T287–T288 | An edit or revert loses approval eligibility, not historical approval rows. Compare semantics, not report IDs or elapsed time: unavailable blocks; changed evidence requires reapproval. | [Comparable fields][impact] |
| T289–T290 | Calculate lifetime effects from original upload/last activity, including equality at expiry and next-sweep consequence. Unknown counts cannot be displayed as zero. | [Lifetime policy](../../../crates/admin/src/domain/impact_lifetime.rs) |
| T291–T292 | Keep existing projects/cards. At limit generation may start; above limit neither add nor start. Confirmed projects are unaffected. | [Card policy](../../../crates/admin/src/domain/impact_cards.rs) |
| T293–T294 | Keep existing permanent photos; adding requires the existing count to be strictly below the new limit. | [Photo policy](../../../crates/admin/src/domain/impact_photos.rs) |
| T295–T296 | Size, shortest edge and format restrictions apply to new uploads only; no revalidation of stored files. | [Upload policy](../../../crates/admin/src/domain/impact_uploads.rs) |
| T297–T298 | Change total attempts for newly queued units, capped at three. Previously queued and processing units keep their assigned limits. | [Attempt policy](../../../crates/admin/src/domain/impact_attempts.rs) |
| T299–T300 | OI8: reducing recovery from 30 to 14 days preserves an already-promised end date D; use 14 only for new deletion requests. | [Recovery policy](../../../crates/admin/src/domain/impact_recovery.rs) |
| T301–T302 | Enabling needs delivered, passing, revision/baseline-bound evidence. No readiness input override; disabling still needs review. | [Readiness](../../../crates/admin/src/domain/flag_readiness.rs) |
| T303–T304 | Reject arbitrary keys and attempts to weaken security, audit or financial integrity, including urgent proposals. Registration does not deliver GR1–GR9's owners. | [Protected policy](../../../crates/admin/src/domain/protected_policy.rs) |
| T305–T308 | Settings port plus shared fake contract: validate ten definitions, exact typed history, matching live pointer, stable seed and stale CAS in the caller's UoW. | [Settings contract](../../../crates/testkit/src/contracts/settings_repository.rs) |
| T309–T312 | Flags port and fake contract support immutable history/CAS/seed for six keys, without a health setter. | [Flag contract](../../../crates/testkit/src/contracts/flag_repository.rs) |
| T313–T316 | Change port and fake contract keep creator, revision, preview and approval identities. Edits conditionally advance the head; stale writers cannot silently win. | [Change contract](../../../crates/testkit/src/contracts/change_repository.rs) |
| T317–T319 | Seed ten settings and six OFF flags plus one attributable event in one UoW. Reuse seed identity without overwriting a later publication or creating an admin. | [SeedFoundation](../../../crates/admin/src/application/seed_foundation.rs) |
| T320–T322 | Authorize before bounded settings-list read; show definition, live value, effective time and history without writes. | [ListSettings](../../../crates/admin/src/application/list_settings.rs) |
| T323–T325 | Authorize before bounded flag registry read; state and descriptions are available even when readiness is unknown. | [ListFlags](../../../crates/admin/src/application/list_flags.rs) |
| T326–T328 | Detail requires the exact known setting key; never substitute another subject's history. | [GetSetting](../../../crates/admin/src/application/get_setting.rs) |
| T329–T331 | Version lookup requires typed subject plus version identity; preserve the historical value and actor. | [GetVersion](../../../crates/admin/src/application/get_version.rs) |
| T332–T334 | Read the requested draft, its current head, review and baseline without updating any of them. | [GetChange](../../../crates/admin/src/application/get_change.rs) |
| T335–T337 | A save validates policy and expected head, appends one attributed revision and audit, and does not publish. Stale concurrent save conflicts. | [SaveDraft](../../../crates/admin/src/application/save_draft.rs) |
| T338–T340 | Gather typed evidence outside write locks; recheck head/baseline when saving the immutable preview and audit. No lifecycle/vendor/financial call. | [Preview](../../../crates/admin/src/application/preview.rs) |
| T341–T342 | SQL checks enforce per-key values and XOR numeric/format representation. A live pointer must reference the same setting. | [Settings schema](../../../crates/infra-postgres/migrations/0003_settings.sql) |
| T343–T344 | Flag membership, per-publication uniqueness and matching boolean version pointers also hold in PostgreSQL. | [Flag schema](../../../crates/infra-postgres/migrations/0004_flags.sql) |
| T345–T346 | Runtime may move authorized pointers, not rewrite registry policy or alter immutable version rows. | [Registry protection](../../../crates/infra-postgres/migrations/0005_registry_immutability.sql) |
| T347–T348 | Schema binds draft head, exact subject baseline, immutable review links and matching approver; no unchecked polymorphic ID. | [Review schema](../../../crates/infra-postgres/migrations/0006_change_review.sql) |
| T349–T350 | Same settings contract on restricted SQL adapter tests history, bounds, matching pointers and insert-if-unseeded semantics. | [Real settings contract](../../../crates/infra-postgres/tests/integration_settings_repository.rs) |
| T351–T352 | Real flag adapter proves the same OFF seed, history and CAS invariants as the fake. | [Real flag contract](../../../crates/infra-postgres/tests/integration_flag_repository.rs) |
| T353–T354 | Race stale saves and preserve original creator attribution; real and fake run the same change contract. Repository proof alone is not service-level audit atomicity. | [Real change contract](../../../crates/infra-postgres/tests/integration_change_repository.rs) |
| T355–T356 | Ready means genuinely migrated **and** seeded registry; classify missing/unavailable/unseeded storage without leaking infrastructure. | [Real health probe](../../../crates/infra-postgres/tests/integration_health_probe.rs) |
| T357–T358 | Runtime-role fixture separates setup from behavior: seed retry preserves state, stale saves have one winner, audit failure rolls back changes. | [Real services](../../../crates/infra-postgres/tests/integration_settings_services.rs) |
| T359–T360 | Console forms retain safe input on localized 422, report stale 409, and redirect after draft-only success. | [Settings HTTP](../../../crates/web/tests/settings.rs) |
| T361–T362 | Preview shows exact draft versus live, preservation rules and unknown counts in FA/EN; viewport choice is presentation only. | [Preview HTTP](../../../crates/web/tests/preview.rs) |
| T363–T364 | `app` selects adapters, separates migration/runtime roles, runs seed through the service and moves health to ready. Process-local fake state is not shared storage. | [Seed command](../../../crates/app/tests/integration_seed_foundation.rs) |
| T365 | Checkpoint: default 202/202, featured 203/203, real infra-postgres 28/28. AC-ADM-046 here is **preview/domain only**; real lifetime populations can remain unavailable. | [Phase 4 checkpoint in tasks](../tasks.md#phase-4-user-story-2--inspect-and-safely-prepare-settings-p1); [Safe changes][safe] |

## Phase 5 · US3 — Make only the reviewed version effective

| Tasks | Lesson | Skill or evidence |
| --- | --- | --- |
| T366–T367 | Publication decision uses exact approval, head, live baseline and due time. Same-value ABA invalidates; unrelated subjects do not. Urgency cannot bypass review. | [Publication domain](../../../crates/admin/src/domain/publication.rs) |
| T368–T371 | Port and fake contract: same payload/identity yields one outcome; different payload conflicts. Due reads do not claim work. Reopen retryable evidence blocks only after recheck; stale finalizers cannot overwrite a result. | [Publication contract](../../../crates/testkit/src/contracts/publication_repository.rs) |
| T372–T374 | Approval binds preview, revision, subject baseline and comparable evidence. Same admin may approve an ordinary change in a separate step; unavailable impact never permits approval. | [Approve](../../../crates/admin/src/application/approve.rs) |
| T375–T377 | Immediate Publish rechecks in a short transaction and commits version, pointer, completion and success audit together. Stable identity handles retry; urgency still needs confirmation. | [Publish](../../../crates/admin/src/application/publish.rs) |
| T378–T380 | Schedule creates a durable request and audit, no live write. Store UTC + zone, scheduler + security epoch, matching approver and any reschedule link. | [SchedulePublish](../../../crates/admin/src/application/schedule_publish.rs) |
| T381–T383 | Read exact request state, authority, approver, reason and times without polling the due runner or changing the result. | [GetPublication](../../../crates/admin/src/application/get_publication.rs) |
| T384–T386 | Worker selects bounded due work; final lock order scheduler → draft → request → subject. Invalid authority cancels terminally, even after reactivation. Otherwise compare current evidence; overdue success is once at actual execution time. | [ScheduledPublish](../../../crates/admin/src/application/scheduled_publish.rs) |
| T387–T389 | Rollback selects a historic version of the same subject, creates an attributed draft and audit, then reuses ordinary review. It does not move the live pointer on submission. | [Rollback](../../../crates/admin/src/application/rollback.rs); [later J5 regression](../evidence/t475-j5.md) |
| T390 | Fake service publishes 30 → 14 while preserving pending D; this proves published recovery policy, not account deletion. | [Published recovery policy](../../../crates/testkit/tests/published_recovery_policy.rs) |
| T391–T392 | Worker crate drives only bounded application services with graceful shutdown; controlled time tests resumption once. | [Service loop driver](../../../crates/worker/tests/scheduled_loop.rs) |
| T393–T394 | SQL enforces one request per approval, compatible state/result/times, matching approver, indexed due work and retained cancelled predecessor. | [Publication schema](../../../crates/infra-postgres/migrations/0007_publications.sql) |
| T395 | Isolate two runtime connections, authority identities, evidence/clock and test-owned fault controls before interpreting a race. | [Publication fixture](../../../crates/infra-postgres/tests/support/publication.rs) |
| T396–T397 | PostgreSQL runs shared contract plus independent connection/worker–HTTP races. Conditional finalization and stable ID, not a process timer or lease, produce one effect. | [Real publication contract](../../../crates/infra-postgres/tests/integration_publication_repository.rs) |
| T398 | Precommit crash leaves pending work recoverable and no visible success version/pointer/audit. | [Precommit fault](../../../crates/infra-postgres/tests/integration_precommit_failure.rs) |
| T399 | Lost commit acknowledgement is a different failure: look up the established outcome by publication ID before retrying. | [Lost acknowledgement](../../../crates/infra-postgres/tests/integration_lost_ack.rs) |
| T400 | If audit append fails, the publication cannot partially commit or report success. | [Audit atomicity](../../../crates/infra-postgres/tests/integration_publication_audit_atomicity.rs) |
| T401 | Restricted SQL storage corroborates the new live recovery policy, preserved history and pending D; no claim of downstream execution. | [Real OI8](../../../crates/infra-postgres/tests/integration_published_recovery_policy.rs) |
| T402–T403 | Bind full-page/htmx forms to exact review and timing. Reject gap/overlap/new past times; show localized block/cancellation, with different-admin rescheduling under fresh identity. | [Publication forms](../../../crates/web/tests/publication_forms.rs) |
| T404–T405 | Detail and rollback forms keep versions and scheduler/worker/approver distinct; show scheduled vs actual time and terminal cancellation history. | [Rollback HTTP](../../../crates/web/tests/rollback.rs) |
| T406–T407 | Only app composition selects fake or real dependencies; worker calls services and rechecks the scheduler rather than trusting client-supplied worker identity. | [App worker integration](../../../crates/app/tests/integration_worker.rs) |
| T408 | Checkpoint: default 261/261, featured 262/262, integration 48/48. AC-ADM-016–020/044–046 confirmed on fakes/real for the Foundation publication boundary. | [T408 checkpoint](../../../phase-5-t408-checkpoint.md); [Safe changes][safe] |

## Phase 6 · US4 — Investigate attributable, protected history

| Tasks | Lesson | Skill or evidence |
| --- | --- | --- |
| T409–T410 | Typed filters, a half-open period, finite 1–100 limit and ascending `(occurred_at,id)` cursor make same-time rows distinguishable. | [Audit query](../../../crates/admin/src/domain/audit_query.rs) |
| T411–T413 | Authorize the current admin before repository access. Mock checks order/no writes; fake checks filtered, gap-free pages. Search returns sanitized DTOs. | [SearchAudit](../../../crates/admin/src/application/search_audit.rs) |
| T414–T415 | Accepted OTP request/challenge issuance gets its own attributable event; making it unauditable must prevent success. No code in the event. | [OTP request driver](../../../crates/testkit/tests/audit_otp_request.rs) |
| T416–T417 | `PrimaryVerified` records restricted proof verification separately from second-factor sign-in; audit failure rolls it back. | [OTP verification driver](../../../crates/testkit/tests/audit_otp_verify.rs) |
| T418 | Real inventory exercises typed action shapes, exact retry/redaction and cancellation attribution. Inventory size belongs to the tested revision. | [Real action inventory](../../../crates/infra-postgres/tests/integration_audit_actions.rs) |
| T419–T420 | Real issuance and primary verification prove separate committed actions and failure atomicity, not two logins. | [Request](../../../crates/infra-postgres/tests/integration_audit_otp_request.rs), [verify](../../../crates/infra-postgres/tests/integration_audit_otp_verify.rs) |
| T421–T422 | Passkey and TOTP sign-in record safe factor names and the signing-in admin; neither proof material nor a losing racer's success belongs in history. | [Passkey](../../../crates/infra-postgres/tests/integration_audit_passkey_signin.rs), [TOTP](../../../crates/infra-postgres/tests/integration_audit_totp_signin.rs) |
| T423 | Confirmed enrollment is attributable to the admin enrolling a factor; enrollment material never appears in its evidence. | [Enrollment](../../../crates/infra-postgres/tests/integration_audit_enrollment.rs) |
| T424–T425 | Invitation and recovery record the acting admin separately from the target and preserve applicable eligibility changes. Authorization to enroll is not a new session. | [Invite](../../../crates/infra-postgres/tests/integration_audit_invitation.rs), [recover](../../../crates/infra-postgres/tests/integration_audit_recovery.rs) |
| T426–T428 | Real draft, preview and approval service transactions bind distinct actors/steps to the exact change/review. A historic approval row cannot authorize an edited revision. | [Draft](../../../crates/infra-postgres/tests/integration_audit_draft.rs), [preview](../../../crates/infra-postgres/tests/integration_audit_preview.rs), [approve](../../../crates/infra-postgres/tests/integration_audit_approval.rs) |
| T429 | Request audit has revision/approval/scheduled time, no execution yet. Real SQL exposed a shape constraint requiring execution fields too early. | [Schedule audit](../../../crates/infra-postgres/tests/integration_audit_schedule.rs) |
| T430 | Execution/cancellation audit names the scheduler as actor, trusted system worker as executor and exact approver. Distinguish authorized time, actual time and terminal outcome. | [Publication audit](../../../crates/infra-postgres/tests/integration_audit_publication.rs) |
| T431 | Rollback audit concerns the newly created change and referenced historic version; both old and new attribution survive. | [Rollback audit](../../../crates/infra-postgres/tests/integration_audit_rollback.rs) |
| T432–T433 | Search UI exposes safe filters and next cursor, not edit/delete. Verify current-admin denial independently of SQL immutability. | [Audit HTTP](../../../crates/web/tests/audit.rs) |
| T434–T435 | Capture synthetic canaries through app telemetry: allowlist fields rather than formatting upstream errors, provider URLs, request bodies, cookies or provisioning secrets. | [Diagnostics redaction](../../../crates/app/tests/integration_redaction.rs) |
| T436–T437 | Localized HTML and RFC 9457 JSON must not echo private input, including the request path in `instance`, or claim success after an audit/store failure. | [Problem redaction](../../../crates/web/tests/problem_redaction.rs) |
| T438 | Checkpoint: featured 270/270, default 269/269, integration 63/63. Runtime grants, privileged-DML trigger defense and inability to disable guards/assume ownership were tested separately. These do not protect against a hostile superuser. | [T438 checkpoint](../../../phase-6-t438-checkpoint.md); [Audit][audit] |

### Reading these records against today's source

- A change-page read is not a retry: [GetChangePublications](../../../crates/admin/src/application/get_change_publications.rs) checks current access in a read-only transaction and lists persisted requests for the change. Use the exact publication ID to distinguish a pending/blocked predecessor from a completed successor.
- [T467](../evidence/t467-timezone/README.md) superseded the early resolver, not existing approvals. Timestamps/zone names on approved revisions are immutable. For legacy audit rows, [the SQL repository tests](../../../crates/infra-postgres/tests/integration_audit_repository.rs) distinguish provable zone recovery from **unavailable**; missing evidence neither hides a row nor establishes retry equality.
- [J5's final observations](../evidence/t475-j5.md#t475-completion--reviewed-rollback-and-another-admin-recovery) distinguish a real same-subject index collision from a fake missing recovery form. Both guarded journeys subsequently observed 16 → reviewed rollback → new live version 15; neither the initial browser failure nor the earlier focused unit test proved that journey.

[safe]: ../../../.opencode/skills/tankhor-safe-changes/SKILL.md
[audit]: ../../../.opencode/skills/tankhor-audit/SKILL.md
[impact]: ../contracts/application-ports.md#comparable-impact-evidence-definition-of-the-existing-review-gate
