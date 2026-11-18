# T467 timezone policy — proposal for owner approval

**Status:** Proposed, not adopted. Prepared 2026-11-17.

**Recommendation:** adopt a maintained, pinned-IANA policy, while keeping persisted execution instants and reviewed timing identity immutable. Do **not** adopt blanket acceptance of the 2,220 differential cases: the review leaves **1,076 historical cases unclassified**.

This document records the proposal. It does not authorize or implement a migration, revise authoritative requirements, or complete T467.

## 1. Authority and affected requirements

The applicable hierarchy is:

1. **Constitution v2.0.0** governs engineering and security obligations.
2. `AGENTS.md` identifies the four authoritative product documents listed in `docs/README.md`.
3. Feature `001-admin-foundation` supplies its detailed requirements, plan, data model, contracts and task order.
4. Implementation and characterization tests provide evidence; they cannot silently supersede those requirements.

The product documents require exact-version approval, controlled scheduled publication, immutable history and audit. They do not prescribe Chrono or guarantee its historical offsets:

- `docs/tankhor-prd.md:882–885`: FR-CON-05–08.
- `docs/tankhor-technical-spec.md:478`: P42.
- `docs/tankhor-rust-implementation-pack.md:469–496`: foundation publication workflow and invalidated-approval rejection.
- No applicable timezone-library decision was found in Q01–Q41.

The detailed governing requirements are:

| Source | Relevant contract |
| --- | --- |
| `specs/001-admin-foundation/spec.md:518–541` | FR-012/013: exact reviewed timing, local input/default Tehran, UTC conversion, gap/fold rejection, publication safeguards |
| `specs/001-admin-foundation/spec.md:246–282` | AC-ADM-016–018/044–045: authorized time, invalidated approval, one effect, baseline checks, overdue execution |
| `specs/001-admin-foundation/data-model.md:59–75` | Immutable revisions; persisted UTC plus zone; embedded rules; explicit clock |
| `specs/001-admin-foundation/contracts/application-ports.md:128–133` | Pure resolution, explicit-offset JSON, no context I/O |
| `specs/001-admin-foundation/contracts/http-ui.md:115–128` | Input validation, persisted timing, cancellation semantics |
| `specs/001-admin-foundation/contracts/test-plan.md:185–192` | Tehran/Berlin fixtures, explicit clock, overdue behavior |
| `specs/001-admin-foundation/research.md:96–130` | Canonical timing identity and durable, exactly-once committed effects |

**Explicit Chrono prescriptions require reconciliation:**

- `specs/001-admin-foundation/plan.md:80`.
- Task definitions **T281, T282, T335, T336, T366, T378, T379 and T402** in `specs/001-admin-foundation/tasks.md`.
- Workspace/admin dependency declarations and `ScheduledTime::from_console`.

No constitutional amendment or Q01–Q41 change appears necessary for the proposed timezone policy. Explicit approval of the affected feature-document revisions is necessary.

## 2. Old versus proposed contract

### A. Invariants that remain identical

The revised contract should state:

> Console scheduling MUST preserve the existing calendar-input grammar, numeric representability boundaries, exact zone-string identity, error taxonomy and explicit-clock boundary checks. It MUST NOT impose a scheduling horizon or clamp an out-of-range value.
>
> Resolution MUST accept exactly one matching instant. Ambiguous and nonexistent local times MUST be rejected without choosing an earlier, later or nearby time.
>
> The default zone remains `Asia/Tehran`. Zone identifiers MUST be validated against the explicitly bundled database with exact, case-sensitive matching. Unknown identifiers, arbitrary offsets and environment-dependent zone specifications MUST NOT be accepted as IANA zone input.
>
> The resulting instant MUST fit the existing `time::OffsetDateTime` representation. Local year `+10000` MUST remain admissible where its resolved UTC instant fits that representation. Existing second-resolution historical offsets MUST NOT be rounded to minutes.
>
> Newly submitted schedules MUST remain strictly later than the supplied clock instant. Already-authorized overdue work retains its existing execution semantics.

“Preserve numeric boundaries” does **not** mean that every local tuple must retain the same acceptance result under different timezone rules. Reviewed rule changes can create or remove a gap, fold, or boundary-crossing offset. Such differences must be classified as rule changes, not hidden as parser changes.

The two mandatory examples remain exact requirements:

- `9999-12-31T23:59`, `UTC` → `9999-12-31T23:59:00Z`.
- `+10000-01-01T00:00`, `Pacific/Kiritimati` → `9999-12-31T10:00:00Z`.

The spike proves these examples and selected DST cases—not complete parser or numeric-domain equivalence.

### B. Intentional timezone-data changes

Replace the implementation-specific expectation with:

> New or edited console schedules MUST resolve using the approved, explicitly bundled IANA dataset and resolver version.
>
> Documented differences attributable to reviewed IANA corrections, dataset construction, or recurring-transition support MAY replace the previous Chrono interpretation. Exact equivalence with every historical or far-future Chrono offset is not a product guarantee.
>
> Every observed differential case MUST be classified and dispositioned. An unexplained difference, parser regression, lost boundary, weakened validation or security regression MUST block migration acceptance.

The proposed dependency configuration is:

- `tz-rs = "=0.7.3"`, defaults disabled, `alloc` enabled.
- `tzdb = "=0.7.3"`, defaults disabled.
- Explicit embedded lookup; no local-zone, system-clock, filesystem or environment lookup.
- Lock the actual data dependency and record its version, checksum and IANA identity. The spike resolved **`tzdb_data 0.2.5`, reporting IANA `2026b`**.

Pinning only `tzdb` is insufficient: its data dependency must also be controlled through the reviewed lockfile and dataset-identity checks.

### C. Controlled upgrades

Each resolver or data upgrade must include:

1. Exact dependency, feature, checksum and dataset identity changes.
2. A classified old/new differential report, including acceptance/rejection changes.
3. Review of affected stored zones and pending schedules.
4. Regression tests for boundaries, parsing, identity, persistence and execution.
5. Dependency-policy and release-composition checks.
6. A coordinated deployment plan preventing different application versions from silently resolving new input under different datasets.

An upgrade must never rewrite stored execution instants, hashes, approvals or historical audit records.

## 3. Differential classification

The spike contained **21,492 rows**, representing **19,701 distinct inputs**. There were **2,226 differing rows**, or **2,220 distinct differences**, across 278 zones.

The following classification accounts for all 2,220 distinct differences. Categories describe evidence, not automatic approval.

| Classification | Distinct cases | Finding and disposition |
| --- | ---: | --- |
| Historical correction: Baja California | 8 | Four zone names, July/October 1970. Consistent with IANA’s documented correction of Baja California DST history in release 2025c. Eligible for explicit acceptance after dataset provenance is recorded. |
| Historical dataset/profile difference: Accra | 12 | Old initial offset −968 seconds versus candidate −52 seconds. The different generated histories are verified; this is **not established as a new IANA correction**. Requires explicit profile/history disposition. |
| Future recurring-transition differences | 1,104 | Across 197 zones, sampled dates fall after Chrono’s final explicit transition, while the candidate has a recurring alternate rule. This is strong structural classification, but not independent verification of every resulting offset. |
| Other timezone-data change: British Columbia | 20 | Vancouver/Canada-Pacific differences align with permanent −07 rules. Two cases resolve outside the existing UTC boundary and must be rejected by the full application wrapper; raw resolver output is not application acceptance. |
| Remaining unknown historical differences | **1,076** | Across 94 zones, sampled in years 0000, 1800 and 1900. They must not yet be labeled corrections or accepted differences. |

A concrete recurring-rule example is:

- Berlin `2100-07-01T12:00`
- Existing Chrono result: **11:00Z**
- Candidate result: **10:00Z**

Chrono’s generated Berlin transitions end in 2099; the candidate continues recurring DST rules.

### Parser and validation classification

The differential corpus compared already-separated numeric fields. It did **not** compare production text parsers.

- No resolver rejection changes occurred among those 2,220 differences.
- Exact zone-case rejection, selected invalid zones, Berlin gap/fold rejection and calendar validation passed isolated tests.
- Full grammar, signed-year, lower-boundary, alias-set and complete `ScheduledTime` acceptance equivalence remain unproved.

**Proposed acceptance rule:** approve the *categories of permitted change*, not all currently observed rows. The 1,076 unknown historical cases remain an implementation-acceptance blocker until classified.

### Investigation artifacts

The isolated investigation produced these local, temporary artifacts; they are evidence locations, not production dependencies or permanent repository records:

- `/tmp/opencode/t467-tz-spike/`: candidate resolver probe.
- `/tmp/opencode/t467-tz-oracle/`: separate Chrono oracle.
- `/tmp/opencode/t467-tz-oracle.tsv`: oracle corpus.
- `/tmp/opencode/t467-tz-differences.tsv`: raw differences.
- `/tmp/opencode/t467-tz-review-classification.tsv`: classification of distinct differences.
- `/tmp/opencode/t467-tz-review-rules.tsv`: candidate recurring-rule metadata.
- `/tmp/opencode/t467-tz-tests.log`, `/tmp/opencode/t467-tz-isolated.log`, `/tmp/opencode/t467-tz-deny.log`: prior spike execution evidence.

Preserve the relevant artifacts durably under a separately authorized evidence-recording step before relying on temporary storage for migration acceptance.

## 4. Persisted schedules, approval and display

### Existing publication execution

Persisted revisions and requests store the resolved instant and zone:

- `crates/infra-postgres/migrations/0006_change_review.sql:22–41`
- `crates/infra-postgres/migrations/0007_publications.sql:29–45`

Restoration and worker execution use the stored instant. They do not resolve the zone again. Consequently:

> A timezone upgrade MUST NOT move an existing publication’s execution time. Due selection, overdue execution, authorization, security-epoch checks, baseline/readiness checks, retries and one-effect guarantees remain unchanged.

### Reviewed timing identity

`crates/admin/src/domain/change_hash.rs:34–71` hashes the resolved Unix nanoseconds and exact zone bytes. Existing immutable records therefore retain their identity after a database upgrade.

There is an important pre-publication case:

1. SaveDraft resolves local input into the reviewed revision.
2. SchedulePublish later reparses the submitted local input.
3. `crates/admin/src/domain/publication.rs:298–300` compares it with the approved schedule.

If upgraded rules produce a different instant, the existing exact-review check returns `StaleRevision`. If the input becomes invalid or ambiguous, parsing rejects it earlier.

**Proposed policy:** preserve this rejection. Require a new revision, preview and approval; never silently reinterpret the approved schedule or bypass comparison.

### Existing display and historical fidelity

Current publication and change views format stored timestamps directly:

- `crates/web/src/console/publications.rs:173–181`
- `crates/web/src/console/changes.rs:864–868, 975–976`

They do not reconstruct local wall time from the stored IANA zone.

**Recommended minimal display policy:**

> Existing record views continue to display the stored authorized instant without timezone-rule reinterpretation. Replacing the resolver alone MUST NOT change those displayed timestamps.
>
> The stored zone identifies the reviewed scheduling zone; it is not sufficient evidence of the originally entered wall time.
>
> This migration does not introduce a derived local-wall-time display. Any later such display must explicitly distinguish “current-rules interpretation” from “originally reviewed local time.”

Thus, **no schema change is needed for the recommended policy**.

Guaranteeing original local-wall-time fidelity would require additional durable evidence—original wall time/resolved offset, or a retrievable historical ruleset association. The current schema lacks that evidence. A version label alone would not suffice without the corresponding rules. Such a guarantee would require a separately authorized design; existing rows cannot reliably be backfilled from current rules.

### Existing audit limitation

The review found a separate issue:

`crates/infra-postgres/src/audit_repository.rs:419–428` reconstructs scheduled-request audit metadata with hardcoded `"Asia/Tehran"`. That audit record stores the instant but not its original zone.

This is pre-existing, not caused by migration. It prevents treating that reconstruction as faithful historical zone evidence. It needs a separate owner disposition or narrowly authorized investigation; this proposal neither changes the schema nor silently repairs it.

## 5. Minimum document revision proposal

Paths in the following table are relative to `specs/001-admin-foundation/`, except the root checkpoint report.

| File | Proposed change |
| --- | --- |
| `plan.md` | Replace the named Chrono dependency at line 80; add pinned-data, strict-resolution, upgrade and persisted-instant rules. |
| `spec.md` | Clarify FR-013’s timezone-rule lifecycle and existing-record display policy; explicitly preserve FR-012/037 and security obligations. |
| `data-model.md` | Clarify that UTC plus zone does not promise original wall-time reconstruction; state that upgrades never rewrite stored timing. No table changes. |
| `contracts/application-ports.md` | Define strict embedded resolution, numeric boundaries, exact zone identity and upgrade mismatch behavior. |
| `contracts/http-ui.md` | Define unchanged stored-timestamp display and renewed-review behavior when reparsing changes an approved schedule. |
| `contracts/test-plan.md` | Add parser/boundary differential coverage, classified dataset changes, upgrade persistence and deterministic-runtime tests. |
| `tasks.md` | Add a scoped T467 remediation sequence and an explicit supersession note for the eight named Chrono prescriptions. Preserve their original wording and completion evidence as historical. Preserve **all 491 task identities**. |
| `/phase-8-t467-checkpoint.md` | Eventually record approved policy, classification, actual RED/GREEN and gate results, retaining earlier failed-equivalence evidence. |

No necessary change was identified to the four product-level authoritative documents or Q01–Q41. The policy belongs in the feature requirements and contracts rather than being hidden in a dependency edit.

### Existing characterization tests

Keep all four tests in `crates/admin/tests/scheduled_time_compatibility.rs`:

- Both year-boundary tests remain normative.
- Invalid-zone, precision and gap/fold rejection remain normative.
- Tehran’s 1900 second-offset example remains a pinned-dataset regression; it passes the candidate spike.

The broad Chrono equality corpus becomes a **historical differential oracle**, not a requirement that every offset remain identical. Preserve its input/output evidence. Any later changed expectation requires an approved, named data-change justification; security assertions remain mandatory.

## 6. Exact TDD migration sequence

Only after policy adoption and implementation authorization:

1. **Freeze evidence and complete classification.**
   Retain the Chrono corpus outside the production dependency graph. Resolve the 1,076 unknown cases and validate the proposed dataset’s provenance and zone-name set.

2. **Characterize parser and range before replacement.**
   Test signed/extended years, year zero, lower and upper UTC edges, local dates just outside those edges, leap years, whitespace, padding, delimiters, trailing input, seconds/fractions, invalid components, aliases and exact casing. Distinguish syntax equivalence from approved rule differences. Passing characterization is evidence, not RED.

3. **Capture genuine RED for adopted behavior.**
   Add focused tests for explicitly approved changed mappings, such as Berlin’s 2100 recurring DST result, against the intact Chrono implementation. Add dependency/data-identity checks separately; do not present build failures as behavioral RED.

4. **Implement the smallest resolver replacement.**
   Preserve `ScheduledTime`’s public API and fields. Use exact embedded-name validation, `DateTime::find(...).unique()`, checked conversion into the existing `time` representation, and the existing clock/error policy. Keep JSON parsing unchanged. Do not implement a timezone engine or retain a production Chrono fallback.

5. **Prove application and persistence invariants.**
   Before any needed service change, write its mock/fake tests first. Verify:
   - Both mandatory boundary examples through the real `ScheduledTime` API.
   - Tehran default/current/historical seconds.
   - Berlin gaps, folds and valid neighboring times.
   - Changed resolution cannot consume the old approval.
   - Fresh PostgreSQL reads preserve UTC, zone, revision/digest, publication identity and attribution.
   - Persisted pending/blocked/overdue requests execute once at the stored instant.
   - Existing HTTP displays remain unchanged.
   - No audit/history rewrite or authorization bypass.

6. **Prove deployment properties.**
   Run without system tzdata, localtime files, network or timezone environment settings. Verify workspace feature unification does not enable implicit local-time lookup. Check release composition, Rust 1.98.1 compatibility and the full workspace dependency graph.

7. **Run the complete T467 checkpoint.**
   Repository/Python checks, fixture bootstrap, affected crate suites, default/CI/integration profiles, `just test`, formatting, full-feature Clippy, architecture/design/release/traceability checks, offline workspace and locked release checks, OpenAPI comparison and `cargo deny check`. Record actual counts and exclusions.

The isolated candidate’s passing dependency-policy check is encouraging; it does not establish that the migrated workspace will pass.

The Constitution v2.0.0 historical `GetChangePublications` exception remains limited to its named historical violation. It does not waive test-first requirements for this migration or any future service changes.

## 7. Disposition and approval requested

**Approve the policy direction and document revisions**, subject to:

- No blanket acceptance of unclassified differences.
- Stored instants and current timestamp displays remain unchanged.
- No historical wall-display fidelity guarantee or schema migration.
- Exact-review rejection remains mandatory after changed resolution.
- Full parser/range proof and checkpoint validation remain required.
- The audit-zone reconstruction issue receives separate disposition.

### Review stop record

1. **Completed:** requirements review, differential classification and migration proposal. This file records that result at the owner’s request.
2. **Evidence:** source/graph inspection and existing spike results; a temporary classifier accounted for all 2,220 distinct differences. No new application RED/GREEN or checkpoint success is claimed.
3. **Files changed:** only this proposal file is added by the write request. The preceding review verified all 688 repository files unchanged.
4. **Checkpoint commands:** no new application checkpoint run is claimed for proposal preparation or recording.
5. **Deviations:** no policy adoption, production migration, authoritative-document revision or test modification.
6. **Remaining blockers:** unclassified historical differences, parser/full-range proof, audit-zone disposition, policy adoption and subsequent migration verification.
7. **Next task:** owner approval for T467 contract revision. **T467 remains unchecked; T468/Phase 9 remain unstarted.** No Git-history operations occurred.
