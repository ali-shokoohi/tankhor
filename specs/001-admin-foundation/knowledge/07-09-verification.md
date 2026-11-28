# Phases 7–9: what each verification layer established

Use this map with the original [task definitions](../tasks.md). Each task has one primary skill in its phase. Results refer to recorded checkpoints, not runs performed while writing this guide. For execution order, genuine RED/GREEN and stop conditions, start with the [session skill](../../../.opencode/skills/tankhor-session/SKILL.md).

## Phase 7 · T439–T458 · bilingual, accessible Console

| Task IDs | Lesson | Primary skill |
|---|---|---|
| T439–T442 | Carry allowlisted presentation state across an exact-origin, CSRF-protected preference POST; consume the stored choice on the next page. Never save a draft or carry secrets. | [primary](../../../.opencode/skills/tankhor-console-a11y/SKILL.md) |
| T443–T444 | Instantiate delivered views in both languages and all three themes. Localize prose digits while preserving machine identifiers and direction. | [primary](../../../.opencode/skills/tankhor-console-a11y/SKILL.md) |
| T445–T450 | Link each field error to its control; name the dialog, close action and return target; verify navigation, one h1, reading order and alternatives. | [primary](../../../.opencode/skills/tankhor-console-a11y/SKILL.md) |
| T451–T455 | Check token-driven 44×44 targets, visible focus, reduced motion and opaque fallback. Run semantic regression over instantiated screens; HTML cannot show where focus lands. | [primary](../../../.opencode/skills/tankhor-console-a11y/SKILL.md) |
| T456–T457 | Full-page forms retain the same validation, approval and CSRF rules; distinguish change-page HX fragments using `Vary: HX-Request`. | [primary](../../../.opencode/skills/tankhor-console-a11y/SKILL.md) |
| T458 | Qualify the checkpoint by layer. The preference navigation follow-up matters: writing the cookie did not mean the next view consumed it. | [primary](../../../.opencode/skills/tankhor-session/SKILL.md) |

[T458 report and correction](../../../phase-7-t458-checkpoint.md#owner-follow-up-stored-preference-consumption-t442-correction): after the cookie correction, web passed 68/68 and integration 63/63. The 14-screen HTTP matrix checked rendered HTML; no executable focus, assistive technology or physical-device result follows from that count.

## Phase 8 · T459–T467 · disabled flags and readiness

| Task IDs | Lesson | Primary skill |
|---|---|---|
| T459 | Verify the exact six canonical OFF defaults against the registry and fake/real seed contracts. Registration is not capability delivery. | [primary](../../../.opencode/skills/tankhor-safe-changes/SKILL.md) |
| T460–T462 | Exercise enablement through the actual service chain. Failed, unknown or NotDelivered readiness cannot approve or enable; current evidence, revision and baseline must still match. | [primary](../../../.opencode/skills/tankhor-safe-changes/SKILL.md) |
| T463–T464 | Compose trusted evidence with real runtime pools. Read durable blocked reason, OFF value and unchanged live history on a fresh connection, not from a mock response. | [primary](../../../.opencode/skills/tankhor-safe-changes/SKILL.md) |
| T465–T466 | Register view reads actual live values, describes impact/readiness, submits proposals for review and joins the FA/EN/theme inventory. It is not a direct toggle. | [primary](../../../.opencode/skills/tankhor-console-a11y/SKILL.md) |
| T467 | Separate functional acceptance, the one-time historical service-TDD exception and the independently reviewed timezone migration. | [primary](../../../.opencode/skills/tankhor-session/SKILL.md) |

**Readiness.** [`launch_flags`](../../../crates/admin/src/domain/flag.rs) registers `partner_widget_api`, `percentage_rollout`, `per_user_usage_limits`, `ticketing`, `external_notifications` and `paid_share_billing`. All six remain OFF / NotDelivered in production. `CapabilityEvidenceSource::registered()` is code-owned; no operator, environment or input override. Only a controlled test source can demonstrate delivered + passing evidence. Approve rejects NotDelivered without a persisted approval. If evidence degrades after approval, publish must not write a live version or success audit; commit the blocked disposition where applicable before returning the error. See [`fake_flag_workflow.rs`](../../../crates/testkit/tests/fake_flag_workflow.rs) and [`integration_flag_workflow.rs`](../../../crates/infra-postgres/tests/integration_flag_workflow.rs). An inserted passing report is not proof the services can obtain trusted evidence.

**Historical exception.** [`GetChangePublications::execute`](../../../crates/admin/src/application/get_change_publications.rs) parses the change ID, opens a read-only UoW, looks up the session and administrator, checks current access and reads `publications.for_change`, including the typed blocked reason. Its HTTP failure preceded the fix, but its dedicated service mock/fake tests came **after** implementation. The original service RED and exact invocation cannot be reconstructed. [Final T467 disposition](../../../phase-8-t467-checkpoint.md#final-disposition--t467-complete--phase-8-complete-2026-11-17): functional acceptance passed (CI 339/339, integration 71/71); the Constitution v2.0.0 exception names **only** `001-admin-foundation / T467 / GetChangePublications`. It does not confer retroactive compliance, waive another gate or cover the next edit.

**Timezone policy is a separate decision.** The Chrono advisories and the Jiff range incompatibility were blockers, not waived checks. The [reviewed timezone evidence](../evidence/t467-timezone/README.md) pins tz-rs 0.7.3 / tzdb 0.7.3 / tzdb_data 0.2.5, embedded IANA 2026b, `PACKRATDATA=backzone` / `PACKRATLIST=zone.tab`. Historical and recurring-future differences from the 2025b oracle are intentional. Keep the console grammar, numeric limits and 597 case-sensitive zone names, exclude `Factory`, reject gaps/folds and preserve approved UTC instants and approval identity. New audit events store exact zone evidence; legacy projections may show *unavailable*, not a guessed zone or successful retry match. The sampled corpus is not proof of equality over all dates.

## Phase 9 · T468–T491 · executable journeys and final gates

| Task IDs | Lesson | Primary skill |
|---|---|---|
| T468–T469 | Debug-only seeded fake `serve` works with no DB, object store or vendor; use primary plus second factor through the executable. Production never falls back. | [primary](../../../.opencode/skills/tankhor-browser-fixtures/SKILL.md) |
| T470–T471 | Prepare checked SQL online against a disposable migrated schema, check all-target/all-feature freshness, then validate locked offline compilation. | [primary](../../../.opencode/skills/tankhor-quality-release/SKILL.md) |
| T472–T474 | Pin Playwright and axe, separate discovery/bridge setup from acceptance, prove signed virtual authenticators, outbound denial and teardown on both projects. | [primary](../../../.opencode/skills/tankhor-browser-fixtures/SKILL.md) |
| T475 | Same J5 journey on fake and real; reviewed rollback leaves history intact and another administrator's old cookie is actually sent and refused after recovery. | [primary](../../../.opencode/skills/tankhor-browser-fixtures/SKILL.md) |
| T476–T477 | Missing mounted dialog was the observed RED. Native keyboard behavior passed once mounted; distinguish dismissal from a confirmed publish POST. | [primary](../../../.opencode/skills/tankhor-console-a11y/SKILL.md) |
| T478–T481 | Measure contrast on rendered layers without rounding; fix the token role. Measure actual clipping across widths and zoom-equivalent reflow; fix logical sizing/wrapping. | [primary](../../../.opencode/skills/tankhor-console-a11y/SKILL.md) |
| T482 | Dual-backend editor/axe matrix, safe preference redirect, no-JS TOTP/no-htmx management and initialized local Swagger under unchanged CSP. | [primary](../../../.opencode/skills/tankhor-console-a11y/SKILL.md) |
| T483–T484 | Enforce ≥90% on present required crates; measure kernel. Future-crate coverage and wallet/generation mutation review remain outstanding. | [primary](../../../.opencode/skills/tankhor-quality-release/SKILL.md) |
| T485–T486 | Refuse full release without owning-feature GR1–GR9/J1–J5, launch sign-offs and restore evidence; a passing checker test demonstrates refusal. | [primary](../../../.opencode/skills/tankhor-quality-release/SKILL.md) |
| T487–T488 | Document executable fake/real setup, protected roles and inputs, seed defaults and OFF flags; leave device/assistive/token-freeze worksheet pending. | [primary](../../../.opencode/skills/tankhor-quality-release/SKILL.md) |
| T489–T490 | Verify the release image in disposable infrastructure with separate migrate/seed/serve/worker commands and restricted runtime identity. | [primary](../../../.opencode/skills/tankhor-quality-release/SKILL.md) |
| T491 | Require actual final-mode traceability for all 16 ports, both SMS adapters, both feature graphs, complete unfiltered projects and the remaining Foundation gates. | [primary](../../../.opencode/skills/tankhor-quality-release/SKILL.md) |

**Read the final disposition, not the first failed run.** The [T474 sign-off](../evidence/t474-webauthn.md#owner-sign-off-t474-fixture-setup) records separately authorized app prerequisites. The [J5 report](../evidence/t475-j5.md#t475-completion--reviewed-rollback-and-another-admin-recovery) distinguishes compilation blocks, browser failures and the eventual fake/real passes. The [final T491 gate table](../evidence/phase9-final-groups.md#t491--final-foundation-acceptance) records 25 passing Foundation gate invocations, including unfiltered fake 12/12, real 6/6, isolated setup 7/7, integration 88/88 and kernel 237/256 lines (92.578125%). Counts are per invocation, not additive. The separate readiness checker exited 1: nine guardrails, five full-product journeys, 35 launch items and eight restore blockers. [Physical, assistive and design-owner observations](../checklists/acceptance.md) remain pending. Production restore stays closed; Test X requires an independent WORM journal. A local maintenance or browser pass cannot authorize reopening.
