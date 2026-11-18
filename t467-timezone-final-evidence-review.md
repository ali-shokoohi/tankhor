# T467 — Final timezone evidence review

**Date:** 2026-11-17
**Status:** Evidence review complete; policy not adopted; implementation not authorized by this report; T467 incomplete.

All 1,076 previously unexplained historical cases are classified, and the process-timezone checks produce identical results. The candidate remains viable under an explicitly adopted timezone policy, but it is not an exact Chrono replacement. The scheduled-audit zone defect is a separate integrity blocker.

The investigation changed no repository files. This Markdown report was subsequently added at the owner's request; it records findings and recommendations rather than changing authoritative requirements.

## 1. Difference classification

The corpus contains **21,492 rows**, with **2,226 differing rows / 2,220 distinct differences**.

| Verified cause | Distinct cases | Finding |
|---|---:|---|
| Historical database build profile | **1,088** | All 1,076 previously unknown cases, plus 12 Accra cases. Candidate includes `backzone` history; Chrono uses main-profile backward links. |
| Chrono's finite transition tables versus recurring future rules | **1,104** | Candidate continues applicable recurring rules after Chrono's last generated transition. |
| Baja California historical DST correction | **8** | Reviewed IANA 2025c changes affect the sampled 1970 dates. |
| British Columbia permanent UTC−07, with finite-tail differences in later summer cases | **20** | A mixed cause; these are not all attributable solely to a database-version update. |
| **Unclassified** | **0** | Classification is complete for this sampled corpus. |

### Historical verification

For every one of the **1,088 historical cases across 95 zones**, executable checks established that:

- The zone has a `backzone` definition and an old backward link to another zone.
- Chrono's offset matches the old linked zone and an independently compiled **main-profile** database.
- The candidate's offset matches an independently compiled **packrat/backzone-profile** database.
- The embedded candidate TZif data matches the independently compiled packrat data.
- Both UTC results reconstruct the same submitted local timestamp using their respective offsets.

The candidate generator's pinned Makefile explicitly uses:

```text
PACKRATDATA=backzone PACKRATLIST=zone.tab
```

These are **verified profile differences**, not blanket claims that all candidate historical values are corrections.

| Zone / local date | Old offset | Candidate offset | Cause |
|---|---:|---:|---|
| `Africa/Accra`, sampled year 0000 | −968 seconds | −52 seconds | Old link to Abidjan versus Accra's backzone history |
| `Africa/Addis_Ababa`, sampled year 1800 | +8,836 seconds | +9,288 seconds | Old link to Nairobi versus Addis Ababa's backzone history |
| `Europe/Berlin`, `2100-07-01T12:00` | UTC+01 | UTC+02 | Chrono retains its final standard offset; candidate applies recurring summer time |

Exact dates, offsets, old alias targets, source lines, and every affected zone are recorded in:

- `/tmp/opencode/t467-final-evidence/historical-root-causes.tsv`
- `/tmp/opencode/t467-final-evidence/historical-zone-summary.md`
- `/tmp/opencode/t467-final-evidence/all-root-causes.tsv`

**Scope limitation:** complete classification of this corpus is not exhaustive equivalence over every possible date or input. Two year-10000 Vancouver/Canada-Pacific comparisons are raw-resolver results outside the final `time::OffsetDateTime` boundary; they are not accepted `ScheduledTime` examples.

## 2. Host-timezone independence

Both binaries were run with the same fixed inputs under four process environments. The host's timezone configuration was never modified.

| Process environment | Rows | Differing rows | Distinct differences | Normalized outputs |
|---|---:|---:|---:|---|
| `TZ=UTC` | 21,492 | 2,226 | 2,220 | Identical |
| `TZ=Asia/Tehran` | 21,492 | 2,226 | 2,220 | Identical |
| `TZ=Europe/Berlin` | 21,492 | 2,226 | 2,220 | Identical |
| `TZ` unset | 21,492 | 2,226 | 2,220 | Identical |

All four runs produced the same SHA-256 values:

```text
Oracle:    e026a0cdcdf0ea6797119ed2d245a30daa907adb8e8bbfa84331b99a26b391da
Candidate: 288cfa93e64a23f7ec2a4d4f4f762ff9686a54f67497b9ee35beb8692ceae53f
Diffs:     7d3c604d8c4b649c663db7b18f019f9ea5e660e577c3c06422e43416405d98b3
```

These also match the earlier evidence after normalization. The prior isolated run with system timezone locations masked remains supporting evidence; it was not rerun or relabeled as a new result.

## 3. Scheduled-audit defect and minimum repair

The defect is confirmed by source inspection:

1. `crates/infra-postgres/src/audit_repository.rs:283–287` persists scheduled revision, approval, and UTC timestamp, but omits the schedule's zone.
2. Reconstruction at `:419–428` supplies `"Asia/Tehran"` unconditionally.
3. `crates/web/src/console/audit.rs:218` renders the reconstructed metadata, making the incorrect zone observable.
4. The append retry path at `audit_repository.rs:104–114` compares the reconstructed entry with the incoming entry.

Consequences include an incorrect audit read model for non-Tehran schedules and potentially incorrect idempotency comparisons. **Those retry consequences are source-derived findings; this review did not execute a new PostgreSQL reproduction.**

### Code-only repair versus schema change

A **code-only repair for new writes appears possible** using the existing paired `draft_scheduled_at` / `draft_scheduled_zone` columns. Their database constraint requires paired presence but does not restrict them to draft actions.

For existing rows:

- Recover only from the **exact referenced immutable revision**, where available.
- Do not substitute the current head, reinterpret the stored UTC instant, or silently invent Tehran.
- Standalone audit-port events may lack a recoverable revision. Their treatment needs an explicit decision; a join must not silently hide them.

This is an **existing audit-fidelity and identity issue**, independent of any future requirement to preserve original wall-clock text or tzdb versions. It should be treated as a T467 blocker.

### Minimum future TDD sequence

Before changing the adapter:

1. Shared audit contract: non-Tehran scheduled metadata round-trips exactly.
2. Identical retry succeeds; same identity with a changed zone is rejected.
3. Run the contract against the fake, then demonstrate the intended failure against PostgreSQL.
4. Test exact-revision recovery and explicitly specified unrecoverable-row behavior.
5. Verify authenticated audit rendering shows the preserved zone.
6. Preserve existing actor, approval, revision, append-only, and security assertions.

No new RED/GREEN claim is made for this proposed repair.

## 4. Compatibility and policy decisions still required

### Findings supported by the spike

- Both mandatory numeric boundary cases pass:
  - UTC `9999-12-31T23:59`.
  - Local `+10000-01-01T00:00` in `Pacific/Kiritimati` → `9999-12-31T10:00Z`.
- Strict unique-resolution checks reject the sampled DST gaps and folds.
- Historical second-level offsets are preserved in the tested Tehran case.
- Explicit embedded data avoids host-zone dependence.

### Additional accepted-zone issue

The inventories contain:

- Existing implementation: **597 names**.
- Candidate: **598 names**.
- Removed names: **none**.
- Added name: **`Factory`**.

An executable probe confirmed that the candidate accepts `Factory`. Preserving the current accepted-zone set therefore requires an explicit exclusion or equivalent exact-name allowlist. Case-sensitive membership must also remain enforced because the candidate's lookup API itself is case-insensitive.

### Remaining implementation obligations

The spike accepts numeric fields; it is **not a replacement console parser**. A migration must still prove:

- Existing textual grammar, signs, precision, malformed-input handling, and range behavior.
- Default Tehran handling and exact preservation of supplied zone bytes.
- Final `OffsetDateTime` bounds and strictly-future submission checks using the supplied clock.
- Existing typed error behavior.
- Unchanged JSON-offset parsing.
- No reinterpretation of persisted UTC schedules.
- Unchanged revision/approval identity, worker execution, and HTTP/security behavior.

The policy should explicitly approve the **database profile**, recurring future rules, reviewed IANA changes, and upgrade process—not merely the crate versions.

## 5. Reproducible evidence and proposed durable locations

The reviewed identities are:

- Oracle: `chrono 0.4.45`, `chrono-tz 0.10.4`, IANA **2025b**.
- Candidate: `tz-rs 0.7.3`, `tzdb 0.7.3`, resolved `tzdb_data 0.2.5`, IANA **2026b**.
- Candidate data source commit: `f2710d78a2ea46df0325ad3fc8ff8886dc6ed644`.

The downloaded IANA archive's SHA-512 matches the embedded `VERSION_HASH`:

```text
5ec7f74f14cd2c70a0730e3690e82bd0ba889ac26c96397c16aa08005473c2c86feb47958b52e0301810c8eb908e6d8faf998ffae75b2337a912cc9e52c0f9e9
```

Actual commands, corrected setup failures, source/data hashes, manifests, lockfiles, classifiers, and results are retained in the temporary evidence.

**Proposed repository locations only — none were created:**

| Proposed path under `specs/001-admin-foundation/evidence/t467-timezone/` | Current bytes |
|---|---:|
| `all-root-causes.tsv` | 246,313 |
| `historical-root-causes.tsv` | 148,794 |
| `historical-zone-summary.md` | 8,961 |
| `environment-results.json` | 2,072 |
| `source-and-data-hashes.json` | 375,255 |
| `commands-and-limits.md` | 3,553 |
| `t467-final-evidence-bundle.tar.gz` | 1,692,664 |

The temporary bundle is `/tmp/opencode/t467-final-evidence-bundle.tar.gz`.

SHA-256:

```text
27528597313106f7ab4606b3e668c994db61abf529a9b84d61dc237752bf7843
```

## 6. Execution results and deviations

| Investigation check | Result |
|---|---|
| Locked, offline oracle and candidate builds | Pass |
| Four process-timezone comparisons | Identical outputs |
| Independent main and packrat database compilation | Pass |
| All historical root-cause assertions | Pass: 1,088 cases |
| Complete distinct-difference accounting | Pass: 2,220 cases |
| Accepted-zone inventory and `Factory` probe | Additional accepted name confirmed |
| Repository integrity comparison before saving this report | **689 files, zero changes** |

The earlier candidate-only `cargo deny` check passed without new exceptions. It is **not** a passing production dependency gate. Full checkpoint gates were not rerun for this read-only review.

Corrected setup failures are documented separately from semantic findings. The investigation made no repository modifications, policy adoptions, or Git mutations. Saving this report is a subsequent owner-authorized documentation action only.

## 7. Recommendation and next task

**Proceed to a narrowly scoped policy-adoption decision, not implementation acceptance.** The historical unknowns are resolved, and the candidate is technically plausible under the proposed maintained-IANA policy.

That decision should explicitly cover:

1. The pinned packrat/backzone profile and reviewed future-rule changes.
2. Preservation of the existing zone-name set, including rejection of `Factory`.
3. Controlled timezone-data upgrades without reinterpreting persisted schedules.
4. The scheduled-audit repair and treatment of unrecoverable historical rows.
5. Subsequent strict test-first implementation and full checkpoint validation.

The historical `GetChangePublications` TDD exception remains separate and does not waive future TDD.

**Next task: T467 policy and audit-repair authorization. T467 remains incomplete; T468 and Phase 9 have not started.**
