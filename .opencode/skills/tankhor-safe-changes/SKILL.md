---
name: tankhor-safe-changes
description: Use when preparing or diagnosing a Tankhor setting or flag draft, impact preview, approval, scheduled publication, retry or reviewed rollback.
---

# Trace a safe change from draft to live version

Start with the **subject key, draft head revision, reviewed live baseline version and publication ID**, where present. A displayed value is not an identity: 30 → 7 → 30 is a different baseline. Use this procedure for the Foundation Console. For a question about who authorized an action, use [tankhor-audit](../tankhor-audit/SKILL.md). For deleting media, running generation, executing a financial reversal or delivering a capability, stop at the published policy; those operations belong to the owning feature.

## Choose the observation

Work from the repository root. Console mutations require a current fully verified admin session and a CSRF-protected POST. Use synthetic data for diagnosis. `app` selects one adapter mode for the whole process; neither `web` nor `worker` chooses repositories.

| Question | Smallest useful environment |
| --- | --- |
| Is this value or local time valid? Do these two reports mean the same thing? | Pure `admin` test with explicit clock/evidence. No application startup. |
| Does an edit invalidate approval? Can a retry or a worker move the pointer twice? | `testkit` fake UoW, fixed clock and typed evidence. A mock tests port order; the fake shows resulting state. A separate fake process has a separate store. |
| Is the protected form showing the persisted reason or navigating to a new draft? | Start with `web`'s named test. For an authenticated browser use the guarded J5 app runner; a bare debug fake `serve` is unseeded and does not share state with a separate `seed-foundation` or `worker` invocation. |
| Is a crash, unique index, concurrent connection, role or persisted result involved? | Use disposable real PostgreSQL, the restricted runtime role and `app` composition; do not use a developer or production DB URL. Fake success cannot establish a database constraint. |

Commands below are focused reproductions, not a sequence of release checks. Use the pinned Rust toolchain and nextest 0.9.151; real tests need Docker and the integration fixture. J5 additionally needs the browser dependencies in [the quickstart](../../../specs/001-admin-foundation/quickstart.md).

```sh
cargo nextest run --locked -p admin schedule_time_rejects_ambiguous_nonexistent_or_past
cargo nextest run --locked -p testkit --features fakes --test fake_preview preview_uses_exact_draft_without_live_effects
cargo nextest run --locked -p testkit --features fakes --test fake_scheduled_publish deactivated_then_reactivated_scheduler_cancels_publication
cargo nextest run --locked -p web --test publication_forms review_publish_forms_bind_exact_revision_and_show_zone
env -u DATABASE_URL SQLX_OFFLINE=true cargo nextest run --locked --profile integration -p infra-postgres --test integration_publication_repository aba_live_version_invalidates_approval
env -u DATABASE_URL SQLX_OFFLINE=true cargo nextest run --locked --profile integration -p infra-postgres --test integration_lost_ack lost_commit_ack_resolves_by_publication_id
env -u DATABASE_URL SQLX_OFFLINE=true cargo nextest run --locked --profile integration -p infra-postgres --test integration_audit_rollback rollback_can_create_a_second_reviewed_change_for_the_same_setting
E2E_JOURNEY=J5_foundation_safe_change_and_recovery python3 e2e/run-backend.py fake
E2E_JOURNEY=J5_foundation_safe_change_and_recovery python3 e2e/run-backend.py real
```

## Decide whether a proposal can advance

1. **Inspect the registry.** `GET /console/settings/{key}` gives definition, unit, live value and history. The nine integer defaults (inclusive ranges) are: `buyer_temp_photo_days` 14 (1–30), `studio_temp_upload_days` 30 (7–90), `studio_auto_draft_days` 30 (1–90), `account_recovery_days` 30 (14–90), `studio_max_cards` 50 (1–100), `buyer_max_permanent_photos` 5 (1–10), `upload_max_mb` 15 (1–25), `upload_min_shortest_edge_px` 512 (256–1024), `generation_max_attempts` 3 (1–3 total attempts). `upload_formats` starts with JPEG, PNG, WebP and HEIC; only subsets containing JPEG are valid. No arbitrary keys, policy edits, security/audit-off switches or financial bypass. Seed with the assigned stable IDs only in the appropriate app fixture; a rerun preserves published values and creates no administrator.
2. **Save one subject.** POST the setting/flag draft with expected head, typed value, reason and timing. A successful save appends a revision and audit; the live pointer stays put. For 422, retain valid input and correct the named field. For 409, read the current head and reconcile before a new submission. Reverting a value still makes a new revision.
3. **Preview that exact revision against that subject's live version.** Inspect provenance and effect rules below. An authoritative empty population is known zero; unavailable is not zero. Review compares subject/revision, baseline version, policy/source identity, effect rules and applicable changed/already-due counts. A new report ID or later assessment time alone changes none of them. There is no TTL. Missing required evidence blocks; changed semantic evidence needs a fresh preview and approval.
4. **Approve, then publish or schedule.** Ordinary changes allow the same admin to approve in a distinct step; urgency does not waive preview, approval or confirmation. Six flags start OFF; registration is not delivery. Enabling needs delivered, passing evidence for the reviewed subject/revision/baseline. Failed, unknown, stale or not-delivered evidence cannot be overridden; disabling still goes through review.
5. **Read the outcome.** Use `GET /console/changes/{id}` for the head and its requests (`GetChangePublications` reads persisted state); follow the exact request to `/console/publications/{id}`. Pending is durable work, blocked carries a prerequisite reason, cancelled is terminal, completed points at an immutable new version. Success requires version append, pointer move, result and success audit in one UoW. One approval has one request identity; payload changes conflict. On uncertain acknowledgement look up the same ID before retry. A worker selects bounded due work without consuming it, rechecks authority, head, approval, baseline, due time and evidence, then conditionally finalizes. No lease to clear. Visibility starts at commit; `applied_at` records execution, not a measured commit instant.

| Policy being lowered or changed | Explain in the preview |
| --- | --- |
| Temporary photos/uploads; auto-drafts | Recalculate from **original upload** or **last activity**, respectively, not from publication. Show changed/already-due counts or unavailable. Due items go to the owning feature's next sweep after publication; preview deletes nothing. |
| Card / permanent-photo limits | Keep existing items. Above card limit: no additions or generation start; at limit: start permitted, no addition beyond it. Confirmed projects unaffected. Add permanent photos only when below limit. |
| Upload rules / attempts | Apply format, size and shortest-edge rules only to new uploads. Apply new total attempts only to newly queued units; queued/processing units keep assigned/starting limits. |
| Recovery window (OI8) | On 30 → 14, a pending deletion keeps the end date D already shown. Only new requests use 14. `published_recovery_policy_is_new_requests_only_postgres` proves the published policy, not a deletion executor. |

## Diagnose by symptom

| Symptom → smallest observation | Cause → correction | Verify → limit |
| --- | --- | --- |
| Shorter lifetime preview cannot be approved → read **known/unavailable** and source, not just the printed count. | Absent population provider cannot establish zero. Keep blocked; compare recovered authoritative evidence to the original report. Identical fields can permit retry; changed counts require fresh review. | `preview_uses_exact_draft_without_live_effects`; live version stays fixed. Synthetic counts illustrate rules, not production population sizes. |
| Scheduled change missed its time → read exact state, persisted reason, scheduler and captured epoch. | Unchanged valid approval/evidence can run once when service resumes, without backdating. Same-subject ABA needs new review; unrelated changes do not. Invalid scheduler/epoch cancels even after reactivation. Another active verified admin must create a newly reviewed request referencing the cancelled predecessor. | `aba_live_version_invalidates_approval`, `deactivated_then_reactivated_scheduler_cancels_publication`, `overdue_effect_is_not_backdated`; do not reopen a terminal row. |
| Local time refused → check selected **case-sensitive** zone and compare to explicit `now`. With now 2026-01-01Z, Berlin 2026-03-29 02:30 does not exist and 2026-10-25 02:30 occurs twice. | Choose an unambiguous strictly future local minute. Default zone is Asia/Tehran; JSON time values require explicit `Z` or numeric offset (no management JSON endpoint). A timing/zone edit changes reviewed identity. | `schedule_time_rejects_ambiguous_nonexistent_or_past` and `json_schedule_time_requires_explicit_offset`. Newly entered past time is invalid; already-authorized overdue work uses its stored instant. |
| Browser stays on `/rollback` → distinguish the URL from the result of `create_draft` in a migrated real fixture. | In J5 the old unique subject index collided with the retained original draft. The accepted fix keeps a nonunique subject-history index and a stable form operation ID for the new draft. Use the selected historical subject/version to start a fresh preview → approval → publication. Never remove the original draft to make space. | `rollback_can_create_a_second_reviewed_change_for_the_same_setting`; J5 observed live 16 until reviewed rollback restored 15 **as a new version**. The URL alone did not establish an HTTP status. Rollback cannot undo effects already executed elsewhere. |

**Historical time evidence.** Early T281/T402 wording records Chrono/chrono-tz (2025b). The accepted T467 replacement uses tz-rs/tzdb with embedded IANA 2026b packrat/backzone data, the original 597 names excluding `Factory`, and no host zone files. The sampled historical and future differences are documented, not universal equivalence. Only new/revised input is resolved; never recompute an approved UTC instant, zone, digest or approval under newer rules, or claim a stored timestamp reconstructs the original wall text. See [T467's bounded comparison](../../../specs/001-admin-foundation/evidence/t467-timezone/README.md).

**Evidence:** [registry, transitions and transactions](../../../specs/001-admin-foundation/data-model.md), [comparable fields and retry](../../../specs/001-admin-foundation/contracts/application-ports.md#comparable-impact-evidence-definition-of-the-existing-review-gate), [Console forms](../../../specs/001-admin-foundation/contracts/http-ui.md), [worker implementation](../../../crates/admin/src/application/scheduled_publish.rs), [rollback implementation](../../../crates/admin/src/application/rollback.rs), [J5 failure and final fake/real observations](../../../specs/001-admin-foundation/evidence/t475-j5.md).
