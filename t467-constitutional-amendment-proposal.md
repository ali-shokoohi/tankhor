# Proposed amendment: T467 historical service-test ordering exception

**Status: proposal only — not approved, adopted or applied.**
**Proposed version: 2.0.0, from 1.2.0.**
**Proposal date: 2026-11-17.**
**T467 remains pending.**

This proposal is based on the actual Constitution, repository `AGENTS.md`,
`docs/README.md`, relevant provisions of `specs/001-admin-foundation/tasks.md`,
and `phase-8-t467-checkpoint.md`. It accepts the established chronology without
reinvestigating it. Creating this proposal file does not adopt the amendment.

## 1. Constitutional change and rationale

The proposed amendment would authorize **one historical checkpoint acceptance
despite a recorded process violation**. It would not redefine that implementation
as test-first or create a general waiver mechanism.

### Affected provisions

Line references refer to the Constitution version 1.2.0 reviewed for this proposal.

| Provision | Current requirement | Proposed treatment |
| --- | --- | --- |
| Principle III, `.specify/memory/constitution.md:85–89` | Mock and fake service tests must be written and observed failing before service implementation. | Preserve the requirement and the finding that it was violated. |
| Development Workflow §7, `:254–259` | Repeats mandatory service-level test-first ordering. | Preserve the requirement; narrowly permit checkpoint acceptance despite this historical violation. |
| Governance, `:266–269` | A known violation blocks completion until corrected or an amendment is approved. | Add the specific approved-amendment disposition described below. |
| Principle I, `:23–25`; Development Workflow §§1–2, `:229–235` | Genuine test-first development; later tests do not establish TDD. | Preserve unchanged; explicitly prohibit retrospective compliance claims. |

**Change location:** add the following subsection at the end of **Governance**,
immediately before the version/date footer. Leave the existing principle and
workflow requirements intact.

### Exact proposed normative text

```markdown
### One-time historical acceptance provision — 001-admin-foundation / T467 / GetChangePublications

This provision applies exclusively to the historical implementation of
`GetChangePublications` in
`crates/admin/src/application/get_change_publications.rs`, delivered during
T464 remediation for feature `001-admin-foundation` and reviewed at checkpoint
T467. It does not apply to any other service, task, feature, checkpoint or
subsequent implementation change.

1. The historical finding MUST remain explicit: an intended HTTP-level failing
   test preceded the implementation, but the dedicated mock and fake
   application-service tests were written after the service implementation.
   Those tests subsequently passed. Service-level test-first TDD was NOT
   followed as required by Principle III and Development Workflow and Quality
   Gates §7. Neither the preceding HTTP failure nor subsequent passing tests
   establishes compliance with that service-level ordering requirement.

2. Solely for this historical violation, the project owner MAY accept T467
   notwithstanding the completion block imposed by Governance. This permission
   becomes effective only after this amendment is explicitly approved and
   adopted. Adoption permits a separate checkpoint acceptance decision; it
   does not itself mark T467 complete.

3. Acceptance MUST retain separate verdicts for functional acceptance and
   historical TDD process compliance. The historical implementation MUST NOT
   be described as fully compliant with the original service-level test-first
   rule. The disposition MUST identify this provision and state that T467 was
   accepted with the documented historical exception.

4. All existing applicable mock, fake, HTTP, shared-contract and integration
   coverage, functional acceptance requirements and checkpoint verification
   gates MUST remain valid and passing. This provision waives no behavioral,
   security, architectural, authorization, localization, accessibility,
   persistence or release-composition requirement. Any other unresolved
   violation or invalidated acceptance evidence continues to block completion.

5. The checkpoint record MUST preserve the actual evidence and its limitations.
   The preserved session record establishes the historical ordering; the
   original write calls, timestamps and exact dedicated-test invocation are
   unavailable in the current review context. No preceding intended mock/fake
   service-level RED is established. Later passing executions establish GREEN
   only. Missing evidence MUST NOT be invented, and production code or tests
   MUST NOT be altered to manufacture retrospective RED.

6. Principle I, Principle III and all test-first workflow requirements remain
   mandatory for every future implementation change, including changes to
   `GetChangePublications`. This provision creates no standing owner-waiver
   authority, automatic precedent or entitlement to a comparable exception.
   Any proposed additional exception requires its own constitutional amendment
   under Governance.

7. This provision changes no Q01–Q41 decision, product requirement or acceptance
   criterion. It grants no authorization to begin T468 or Phase 9, declare an
   optional capability delivered, claim full-product release readiness, commit,
   push or alter Git history.

8. After the separate T467 acceptance decision, this provision remains a
   historical record only. It cannot be reused to excuse subsequent work or
   another deviation. Its sole effect is to permit the specifically documented
   historical checkpoint disposition without erasing the process violation.
```

## 2. Version and date impact

**Recommend `1.2.0 → 2.0.0` — MAJOR.**

The Constitution's Governance rules at lines 277–281 require:

- **MAJOR:** incompatible principle removals or redefinitions.
- **MINOR:** added principles/sections or materially expanded obligations.
- **PATCH:** non-semantic clarification or correction.

Although expressed as an added subsection, this is substantively an
**incompatible, narrowly scoped redefinition of the mandatory completion
consequences** of the service-level test-first rule: a checkpoint previously
blocked by that violation could now be accepted without correcting the
historical ordering.

Its small scope does not make it a clarification. Nor does the addition merely
expand obligations. Consequently, **MAJOR is the appropriate classification**,
while the general TDD obligations remain intact.

### Proposed footer upon adoption

If adopted on **2026-11-17**:

```markdown
**Version**: 2.0.0 | **Ratified**: 2026-11-03 | **Last Amended**: 2026-11-17
```

If adoption occurs later, use the actual adoption/amendment date. The original
ratification date must remain unchanged. This proposal itself changes neither
version nor dates in the Constitution.

## 3. Traceability and governance rationale

### Source requirement and decision references

These are the existing task-level traceability references, not newly invented
requirements:

- **Feature:** `001-admin-foundation`.
- **Implementation context:** T464 web remediation.
- **Acceptance disposition:** T467.
- **T464 requirement references:** FR-017, FR-018, FR-019, FR-020, FR-CON-32;
  AC-ADM-033–036.
- **T467 requirement references:** FR-CON-32, FR-CON-37.
- **Historical evidence:** `phase-8-t467-checkpoint.md`, particularly current
  sections 2, 4 and 5; `tasks.md:874–899`.
- **Owner proposal:** the request for a one-time historical acceptance provision.
  **It is not approval of this exact amendment.**
- **Q decisions changed:** none. No Q01–Q41 decision is used as authority to
  waive TDD.

The source registry, `docs/README.md`, remains unchanged. The proposal addresses
constitutional process governance, not the interpretation or alteration of
product requirements.

### Rationale

The violation concerns an irreversible historical ordering. Later tests can
verify behavior but cannot make their execution precede implementation. The
proposed resolution permits an honest acceptance decision while retaining:

1. The violation finding.
2. Existing functional evidence.
3. All remaining completion gates.
4. Strict future test-first requirements.

## 4. Test, delivery and compatibility impact

### Test and delivery impact

No implementation or test changes are proposed.

The checkpoint currently records:

- Dedicated mock/fake read-service tests: **2/2 passed**, without preceding
  service-level RED.
- Blocked-publication HTTP tests: **7/7 passed**.
- Complete web suite: **80/80 passed**.
- Workspace suite: **324/324 passed**.
- Integration suite: **67/67 passed**, including flag workflow **8/8**.
- The listed formatting, lint, dependency, architecture, release-feature and
  design checks passed.
- Traceability checking was **partial structural verification**, not final
  Phase 9 verification.

These are previously recorded results, **not new executions for this proposal**.
Acceptance must ensure that this evidence still applies to the implementation
being accepted. Any intervening change affecting it requires the relevant
verification.

### Migration and compatibility

- No database, API, runtime, dependency or data migration.
- Governance compatibility changes: acceptance tooling or reviewers that assume
  constitutional violations always prevent checkpoint acceptance must recognize
  this single explicit provision.
- After adoption, a separately authorized record update would need to distinguish:
  - **Functional acceptance: accepted.**
  - **Historical service-level TDD: not followed.**
  - **Checkpoint disposition: accepted under the named constitutional exception**,
    if the owner subsequently makes that decision.
- `tasks.md` currently cites Constitution v1.2.0. Updating that authority reference
  and the checkpoint disposition would be separate, authorized follow-up
  documentation work—not part of this proposal or an automatic consequence of
  adoption.
- Phase 9 and release obligations remain outstanding.

## 5. Required Sync Impact Report

Upon a future approved adoption, replace the existing temporary amendment-review
comment at the top of the Constitution with the following report. It must not
falsely retain the previous `1.1.1 → 1.2.0` amendment as the current review.

```html
<!--
Sync Impact Report — temporary amendment review material; remove before commit.
Version change: 1.2.0 → 2.0.0 (MAJOR).
Approval status: populate with the actual owner approval reference before adoption.
Affected provisions: Principle III service-level test-first ordering;
Development Workflow and Quality Gates §7; Governance completion blocking.
Principle I and general test-first obligations remain unchanged.
Added subsection: One-time historical acceptance provision —
001-admin-foundation / T467 / GetChangePublications.
Removed sections: none. All eight principles are retained.
Rationale: permit a separate T467 acceptance decision for one irreversible
historical ordering violation without declaring the implementation TDD-compliant.
Traceability: feature 001-admin-foundation; T464 remediation; T467 checkpoint;
FR-017–FR-020, FR-CON-32, FR-CON-37; AC-ADM-033–036.
Q01–Q41 decisions changed: none.
Test/delivery impact: all applicable existing coverage, functional acceptance
and checkpoint gates remain mandatory; no retrospective RED; no automatic
checkpoint completion or Phase 9 authorization.
Migration/compatibility: governance disposition only; no runtime, API or data
migration. Dependent templates and commands are not rewritten.
AGENTS.md: no required edit; constitutional precedence already applies.
Separate follow-up: authorized task/checkpoint record alignment and a distinct
owner checkpoint acceptance decision.
Evidence limitations: preserve the historical violation and unavailable original
write/timestamp/exact dedicated-test invocation evidence.
Deferred constitutional TODOs: none.
-->
```

The approval-reference instruction above is a **proposal field**: it must be
replaced by the actual approval reference before adoption. Under Governance
lines 283–287, the temporary report must be removed before any separately
authorized commit.

## 6. AGENTS.md alignment and risks

**No `AGENTS.md` edit is required.** Its opening precedence clause already makes
the Constitution controlling. Sections 2 and 3 should retain their strict
test-first requirements; the proposed provision addresses only historical
acceptance, not permission to implement out of order.

Principal risks and controls:

| Risk | Control |
| --- | --- |
| Exception becomes a general waiver precedent | Exact feature/checkpoint/service scope; no reusable waiver authority. |
| Functional GREEN is presented as historical TDD compliance | Mandatory separate verdicts and preserved violation finding. |
| Other gaps become covered implicitly | Explicitly exclude every other violation and unmet requirement. |
| Stale results are reused after changes | Require evidence to remain applicable and valid. |
| Adoption is mistaken for checkpoint completion or Phase 9 authorization | Separate adoption, checkpoint acceptance and future-work decisions. |

## 7. Remaining owner-approval steps and stop report

1. **Review and explicitly approve the exact normative wording and MAJOR version
   classification**, or request revisions.
2. **Separately authorize adoption** into the Constitution, with actual approval
   reference, amendment date and required Sync Impact Report. No such edit is
   authorized by the proposal request or the request to save this proposal.
3. Review adoption against the Constitution's amendment requirements.
4. Separately authorize task/checkpoint record alignment, preserving evidence
   limitations and the two verdicts.
5. Make a distinct T467 acceptance decision only if all non-excepted requirements
   remain satisfied.

**Completed:** governance proposal for T467; no implementation task closed.
**Evidence:** existing results reviewed; no tests rerun or retrospective RED claimed.
**Files changed:** this proposal file only; no governing document, task list,
checkpoint report, implementation or test changed.
**Deviation disposition:** proposed only; historical violation remains recorded.
**Blocker:** explicit amendment approval and adoption, followed by checkpoint disposition.
**Next task:** T467 governance resolution. T468 and Phase 9 remain unstarted.
