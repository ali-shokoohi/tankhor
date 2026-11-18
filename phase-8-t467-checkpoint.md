# Phase 8 (US6) T467 checkpoint — T459–T467

## Final disposition — T467 COMPLETE / Phase 8 COMPLETE (2026-11-17)

### 1. Authority and separate verdicts

The owner authorized the audit read-model repair, pinned timezone policy/migration,
affected-document reconciliation and completion after every checkpoint gate passes.
**Functional acceptance: PASSED. T467 is accepted with the documented historical TDD
exception; Phase 8 is complete.** T468 and Phase 9 remain unauthorized.

**Historical GetChangePublications service-level TDD: NOT SATISFIED.** Original file-write
calls/timestamps and the exact original dedicated-test invocation remain unavailable;
no preceding intended mock/fake RED is established. Later GREEN is not earlier RED;
earlier HTTP RED is distinct from service-level RED. Governance acceptance uses only the
adopted Constitution v2.0.0 “One-time historical acceptance provision —
001-admin-foundation / T467 / GetChangePublications”. This is not retroactive compliance
or a waiver of future TDD. Constitution and Q01–Q41 are unchanged. Earlier incomplete
dispositions below remain historical evidence.

### 2. Audit implementation and actual RED/GREEN evidence

Append still accepts only a complete validated write-side AuditEntry. Search returns a
typed AuditReadEntry with Known(AuditZone) or Unavailable scheduled-zone evidence.
New events store the exact zone in existing paired timestamp/zone columns. Recovery
checks the exact immutable revision and approval/preview, subject/change/baseline,
schedule instant, digest and chronology; PostgreSQL checks the approval row's own revision
as well. Current-head substitution is forbidden. Unavailable rows retain identity,
attribution, ordering and pagination. Exact retry requires proven complete equality;
changed-zone identity reuse conflicts. Reads never update historical rows.

| Driver | Genuine intended RED before implementation | GREEN |
| --- | --- | --- |
| Shared scheduled_zone_round_trips_and_retries_exactly | PostgreSQL fresh read returned Tehran instead of Berlin | Fake/real round-trip, identical retry and changed-zone conflict pass |
| Mock/fake search_projects_known_schedule_zone_evidence_without_writes | Both failed explicit known-zone projection expectation | Typed projection and authorized read-only interactions pass |
| historical_schedule_without_zone_remains_visible | Search returned PrerequisiteUnavailable instead of the row | Typed Unavailable returned |
| Shared historical_zone_preserves_pagination_and_rejects_unverified_retry | Fake search returned zero instead of three historical rows | Fake/real pagination, attribution and conflict checks pass |
| Fake historical_zone_recovery_requires_exact_revision_approval_and_time | Unavailable instead of exact Berlin evidence; added future-preview case incorrectly Known | Exact old revision recovers; identity/time/digest mismatches remain unavailable |
| PostgreSQL historical_zone_recovers_only_exact_approved_revision | Missing recovery; added approval-row mismatch incorrectly Known | Seven rows retained, only exact evidence recovers; original zone columns remain NULL |
| scheduled_write_requires_valid_zone_and_cannot_encode_unavailable_history | Empty zone accepted as a new event | Invalid, case-mismatched and Factory zones rejected |
| HTTP historical_schedule_unavailable_zone_is_localized_and_attributable | Missing localized unavailable-evidence text | Authenticated FA/EN, identity/actor and no-store pass |

The PostgreSQL recovery test additionally verifies exact append retry succeeds and a changed
zone conflicts without backfill or duplication. These later retry assertions are regression
coverage, not a claimed preceding driver. Focused final mock/fake/shared audit: 8/8;
PostgreSQL schedule: 2/2. Full integration covers all shared real audit cases.
Fluent `audit-zone-unavailable`: EN “The original time zone is unavailable.”;
FA “منطقهٔ زمانی اصلی در دسترس نیست.”. No fabricated Tehran, hidden row, schema migration,
public management JSON API, weakened write validation or changed authorization was introduced.

### 3. Timezone policy, evidence and compatibility

Production uses tz-rs =0.7.3 (defaults disabled, alloc), tzdb =0.7.3 (defaults disabled)
and locked tzdb_data 0.2.5 / IANA 2026b with the reviewed packrat/backzone profile.
No host timezone source, Chrono fallback or advisory exemption is used. The exact original
597-name case-sensitive namespace is tested; Factory, gaps and folds are rejected.
All four pre-migration compatibility tests remain intact, including UTC year 9999 and
local year +10000 resolving into UTC year 9999. A pre-replacement 272-case Chrono grammar
oracle covers numeric whitespace/padding, extended years, invalid calendar/precision,
final UTC boundaries and Validation/InvalidValue; JSON parsing remains unchanged.

pinned_iana_recurrence_and_backzone_replace_finite_legacy_rules failed against intact
Chrono: Berlin 2100 summer returned 11:00Z instead of the approved 10:00Z. It now passes,
with Accra historical-profile and Vancouver cases. Persisted UTC/zone bytes remain
unchanged; a newly resolved different instant changes the draft digest and requires new
review. Existing real persistence, scheduling, retry, worker and HTTP tests pass.

Durable evidence is in `specs/001-admin-foundation/evidence/t467-timezone/`: README,
parser oracle/source, zone inventory and reviewed-evidence.tar.gz (878764 bytes,
SHA256 7cb882ee717aa525b668df58a4297235448c21a521aecf93aba71f83f21024f8).
Every archived member hash was verified. Original sources/locks, IANA identity, commands,
failure logs and limits are retained without binaries/caches. All 2220 distinct sampled
differences are classified and approved: 1088 historical-profile, 1104 finite-tail versus
recurrence, eight Baja corrections and 20 British Columbia cases. This is not a universal
historical-accuracy or all-input equivalence claim; original classifier path limits remain
explicit in the evidence README.

Production policy tests also passed 4/4 under each of TZ=UTC, Asia/Tehran, Europe/Berlin
and unset TZ, with `/etc` and `/usr/share/zoneinfo` hidden and networking isolated by
bubblewrap. Zero ignored/filtered cases. The original spike's identical comparison hashes
remain separately preserved. No system timezone data was changed.

### 4. Actual final checkpoint commands

Cargo commands used CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0. All nextest results
below have zero skipped tests within selected profiles; binary exclusions are intentional.

| Command | Final result |
| --- | --- |
| python3 -m unittest discover -s scripts/tests | PASS 25/25 |
| cargo nextest run --profile fixture-bootstrap -p testkit --status-level fail | PASS 2/2; four binaries excluded |
| cargo nextest run -p testkit --features testkit/fakes,admin/mocks,kernel/mocks --status-level fail | PASS 171/171; three binaries excluded |
| just test | PASS 339/339 |
| cargo nextest run --status-level fail | PASS 338/338; 50 binaries excluded |
| cargo nextest run --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --status-level fail | PASS 339/339; 54 binaries excluded |
| cargo nextest run --profile integration --status-level fail | PASS 71/71; setup PASS; 170 binaries excluded |
| cargo fmt --check | PASS |
| cargo clippy --all-targets --all-features -- -D warnings | PASS |
| cargo deny check | PASS advisories/bans/licenses/sources |
| python3 scripts/check-architecture.py | PASS |
| python3 scripts/check-release-features.py | PASS |
| python3 scripts/check-design-values.py | PASS |
| python3 scripts/check-test-traceability.py --mode partial | PASS structural, supplemented by actual executed suites |
| SQLX_OFFLINE=true cargo check --workspace --all-targets --all-features | PASS |
| SQLX_OFFLINE=true cargo check --release --locked -p app | PASS |
| cargo run --locked -p app -- openapi; compare with docs/openapi.json | PASS, identical snapshot |
| git diff --check | PASS |

The first broad batch encountered missing Some(...) wrappers in the added retry test;
after correction all four full test profiles passed. A paragraph splitting the port table
caused traceability inventory failure; moving it below the table restored PASS. Clippy
then caught imports after statements in the test; moving imports to scope start restored
PASS. These setup/style failures are not behavioral RED. No checked SQL or schema changed;
runtime queries use existing columns, so SQLx metadata regeneration was not required.

Full runs include T460–T464 mock/fake/real acceptance, eight real flag cases, flag HTTP,
the 15-screen FA/EN/theme matrix, accessibility semantics, preference navigation and
security regressions. Six production flags remain OFF/NotDelivered. Controlled passing
evidence remains test-only; release feature enforcement passes.
Logs: /tmp/opencode/t467-audit-timezone-gates/ and t467-audit-timezone-final/;
host-isolation evidence: /tmp/opencode/t467-production-timezone-isolation.json.
Final Clippy/fmt/traceability were run directly again after the import correction.

### 5. Files changed by area

- Admin: audit types/search/port, strict scheduling resolver, policy tests and dependencies.
- Infra-postgres: audit persistence/recovery/retry; real/shared tests and read-type plumbing.
- Testkit: shared audit contracts, historical fake storage/recovery and mock/fake tests.
- Web: safe known/unavailable audit rendering, FA/EN copy and HTTP coverage.
- Root manifests/lock: only the approved timezone dependency replacement.
- Feature spec/plan/data model/application/HTTP/test contracts: narrow approved policy
  reconciliation; task disposition, checkpoint and durable timezone evidence.
Earlier authorized worker lint and test-target metadata repairs remain preserved.

### 6. Deviations and integrity

No new policy deviation or unresolved contract/security blocker remains. The historical
TDD exception above remains explicit. Existing uncommitted work is preserved. Constitution,
Q01–Q41, schemas, immutable audit rows and deny policy are unchanged. All 491 task IDs and
definitions remain; old Chrono task wording is retained as historical evidence with a
separate approved supersession note. No Git mutation was performed.

### 7. Stop and next task

**T467 COMPLETE / Phase 8 COMPLETE, with the historical GetChangePublications TDD exception.**
Stop here. T468 is next in order but unauthorized/unstarted. Phase 9 full-console
composition, browser/E2E/axe, final traceability and remaining release/coverage/mutation
obligations are not claimed complete. The owner handles review and commits.

## Historical final remediation — T467 then INCOMPLETE: Jiff range incompatibility (2026-11-17)

### 1. Scope and disposition

Under **OWNER AUTHORIZATION — T467 FINAL REMEDIATION**, completed the narrow worker lint
repair and verified the actual pinned Jiff API before replacing scheduling behavior.
Constitution v2.0.0 does not prohibit the authorized dependency-list reconciliation.
The directive requires stopping for incompatible Jiff functionality: executable range
compatibility checks establish that stop condition below. T467 remains unchecked;
Phase 8 is not complete, and T468/Phase 9 remain unauthorized.

### 2. Repairs and pre-migration evidence

`crates/worker/src/scheduled.rs` now has `#[must_use]`, accurate `# Errors` documentation
for due-candidate selection, and equivalent `if let` control flow. Selection errors still
propagate; individual execution errors do not stop the loop. Delegation and counting are
unchanged. Pre-edit focused Clippy reproduced all three reported lint errors; post-repair
full-feature Clippy passes. This is a behavior-preserving lint repair, not behavioral RED.

Added four characterization tests in `crates/admin/tests/scheduled_time_compatibility.rs`
before any scheduling implementation change, all passing against existing Chrono:

- `console_preserves_upper_utc_range_and_minute_precision`;
- `console_accepts_local_year_above_utc_range_when_offset_brings_it_into_range`;
- `console_preserves_historical_second_offset`;
- `console_rejects_invalid_zone_case_and_excess_precision`.

These cover range, retained zone, minute precision, historical Tehran second offset,
Berlin gap/fold rejection, case-sensitive zone validation, and Validation/InvalidValue.
Existing time/JSON tests remain intact. Passing characterization is not claimed as RED.

### 3. Verified compatibility blocker

`cargo info jiff@1.0.0` confirms published Jiff 1.0.0, MSRV 1.85, and bundled-database
support. Actual toolchain is rustc 1.98.1. A standalone probe outside this repository
pins `=1.0.0`, disables default features, enables `std` and `tzdb-bundle-always`, and
uses an explicitly nonempty `TimeZoneDatabase::bundled()`, `DateTime::strptime`, and
`to_ambiguous_timestamp(...).unambiguous()` from the published 1.0.0 source.

| Input | Existing ScheduledTime | Jiff 1.0.0 probe |
| --- | --- | --- |
| `9999-12-31T23:59`, UTC | Accepts `9999-12-31T23:59:00Z` | Strict timestamp conversion overflows |
| `+10000-01-01T00:00`, Pacific/Kiritimati | Accepts `9999-12-31T10:00:00Z` | Civil parsing rejects; direct year-10000 constructor also rejects |
| `2026-06-01T12:00`, UTC | Valid minute timestamp | Resolves correctly |
| Berlin spring gap/autumn fold in 2026 at 02:30 | Rejects | Strict path rejects both |

Exact probe diagnostics:

```text
parameter 'year' is not in the required range of -9999..=9999
converting datetime with time zone offset `+00` to timestamp overflowed:
parameter 'Unix timestamp seconds' is not in the required range of -377705023201..=253402207200
```

Probe source/lock/executable: `/tmp/opencode/t467-jiff-compat-probe/`.
This proves an incompatibility of the direct strict path, not impossibility of every
conceivable workaround. No alternate range algorithm, shifted-year lookup, narrowed
acceptance range, new dependency, or public/schema change is implemented or claimed
verified. Owner direction is required under the explicit incompatible-functionality stop.

### 4. Actual commands in this remediation

Cargo build/test commands used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`.

| Command | Actual result |
| --- | --- |
| `cargo nextest run -p admin -p worker --status-level fail` before edits | PASS 55/55, 0 skipped |
| `cargo clippy -p worker --all-targets --all-features -- -D warnings` before repair | FAIL 101: must_use_candidate, missing_errors_doc, single_match_else |
| `cargo nextest run -p admin --test scheduled_time_compatibility` | PASS initially 3/3, then 4/4 with expanded-year case; 0 skipped |
| `cargo nextest run -p worker --status-level fail` | PASS 3/3, 0 skipped |
| `cargo clippy --all-targets --all-features -- -D warnings` | PASS |
| `cargo nextest run -p admin -p worker --status-level fail` after four characterization tests | PASS 59/59 across four binaries, 0 skipped |
| `cargo fmt --check` | PASS |
| `cargo info jiff@1.0.0` | Published metadata/source inspected |
| `cargo run --manifest-path /tmp/opencode/t467-jiff-compat-probe/Cargo.toml` | Build/run PASS; boundary incompatibilities reported |
| `cargo run --locked --manifest-path /tmp/opencode/t467-jiff-compat-probe/Cargo.toml` | PASS; constructor-range failure confirmed |
| `cargo tree --locked --workspace --all-features -e features -i chrono` | Inspected: admin direct and through chrono-tz |
| `cargo tree --locked --workspace --all-features -e features -i chrono-tz` | Inspected: admin introducing edge |
| `cargo deny check` | FAIL 1: RUSTSEC-2026-0543 / RUSTSEC-2026-0555; advisories FAILED, bans/licenses/sources OK |
| `git diff --check` | PASS |
| Baseline SHA-256 scope comparison | PASS: only the four listed files changed; 491 task IDs retained, T467/T468 unchecked |

Full-feature Clippy was repeated after the fourth compatibility test and passed again.

The remaining final gate matrix was not rerun after the mandatory stop: focused flag,
full testkit/bootstrap/Python/workspace/default/CI/integration, architecture/release-feature/
design/traceability, offline/release checks and OpenAPI comparison remain earlier historical
evidence, not current final acceptance. No system-tzdata-free container validation or
complete migration compatibility is claimed.

### 5. Files, scope and governance

This remediation changes worker source, the new admin characterization test, this report,
and the task-list disposition note. Root/admin manifests, Cargo.lock, plan.md, scheduling
implementation, schemas, deny policy and constitution remain unchanged. Dependency-list
replacement awaits a viable migration. All 491 task definitions and checkbox states remain;
the six flags' OFF/NotDelivered policy is untouched. No Git history operation was performed.

Functional acceptance: **NOT PASSED — migration blocked and deny fails**.
Historical service-level TDD compliance: **NOT SATISFIED for GetChangePublications**.
Original file-write calls/timestamps/exact dedicated-test invocation remain unavailable;
no preceding intended mock/fake RED is established, and later GREEN is not earlier RED.
The adopted v2.0.0 historical exception covers only that historical violation. It does not
waive this incompatibility or the dependency gate. T467 is not accepted.

### 6. Remaining blocker

Resolve the Jiff range incompatibility under the exact-contract requirement, then complete
dependency migration and full final verification. Worker lint repair is complete;
the Chrono advisory blocker remains. No alternative approach is assumed approved.

### 7. Next task

**T467**, pending owner disposition of incompatible functionality. Stop before T468.

## Historical checkpoint repair — T467 INCOMPLETE; owner decisions required (2026-11-17)

### 1. Scope and constitutional disposition

Owner authorization: **OWNER AUTHORIZATION — T467 CHECKPOINT REPAIR**. Actual repository
inspection and pre-edit executions reproduced all three previously reported blockers.
Constitution v2.0.0 and its exact historical GetChangePublications acceptance provision remain
unchanged. The historical service implementation remains **NOT service-level TDD-compliant**;
its dedicated mock/fake tests followed implementation. Original write calls/timestamps and the
exact original dedicated-test invocation remain unavailable; no earlier intended service-level
RED is established. Subsequent GREEN is not retrospective RED. Strict future TDD still applies.

Two configuration repairs are complete, but **Phase 8 is not accepted and T467 remains `[ ]`**.
The dependency gate still fails, and restoring worker lint inheritance exposes three existing
source lint errors. Neither is covered by the historical exception.

### 2. Repairs and genuine regression evidence

Before edits, `python3 -m unittest scripts.tests.test_testkit_features scripts.tests.test_workspace`
ran 2 tests and failed both: `fake_approve` lacked a required-feature target declaration, and
worker's inherited lint setting was `None` instead of `True`. These existing failing repository
checks are the configuration regression RED. After the manifest repairs, the same command
passed **2/2**; the full repository suite passed **25/25**.

`crates/testkit/Cargo.toml` now follows the existing `[[test]]` / `required-features = ["fakes"]`
pattern for all 32 missing targets required by `scripts/tests/test_testkit_features.py:66–85`:

- `fake_approve`, `fake_flag_workflow`, `fake_get_change`, `fake_get_change_publications`,
  `fake_get_publication`, `fake_get_setting`, `fake_get_version`, `fake_list_flags`,
  `fake_list_settings`, `fake_preview`, `fake_publish`, `fake_rollback`, `fake_save_draft`,
  `fake_schedule_publish`, `fake_scheduled_publish`;
- `mock_approve`, `mock_flag_workflow`, `mock_get_change`, `mock_get_change_publications`,
  `mock_get_publication`, `mock_get_setting`, `mock_get_version`, `mock_list_flags`,
  `mock_list_settings`, `mock_preview`, `mock_publish`, `mock_rollback`, `mock_save_draft`,
  `mock_schedule_publish`, `mock_scheduled_publish`;
- `publication_repository_fake`, `published_recovery_policy`.

The existing repository requirement covers mock/application targets too; these are identical
metadata repairs, not test renames, deletion, ignores or weakened assertions. Worker now has
the established `[lints]` / `workspace = true` stanza. No lint level was weakened.

The exact previously failing fixture-bootstrap command first reproduced E0433
(`cannot find fakes in testkit`, module configured out), including `fake_approve`,
`fake_get_change`, `fake_get_publication`, `fake_rollback`, and `fake_save_draft`. After metadata
repair it passed **2/2**. The compile failure is configuration evidence, not behavioral RED.

### 3. Execution versus exclusion

Nextest JSON inventories and actual executions were checked separately. Counts below refer to
qualified binary/test identities, not deduplicated test names.

| Invocation/profile | Executed/pass | Skipped tests within selected suite | Binaries excluded by profile |
| --- | --- | --- | --- |
| testkit with explicit fakes/mocks | 166/166 | 0 | 3 |
| fixture-bootstrap, testkit without fakes | 2/2 | 0 | 4 |
| default workspace | 323/323 | 0 | 50 |
| `just test` | 324/324 | 0 | 54 |
| CI with explicit dev-fakes/fakes/mocks | 324/324 | 0 | 54 |
| PostgreSQL integration | 67/67 | 0 | 168 |

Feature-gated targets are unavailable to the no-fakes testkit invocation and are **not** counted
as covered by bootstrap. Bootstrap's two matching tests are
`postgres_fixture_startup_is_idempotent_and_waits_for_readiness` and
`fixture_roles_are_idempotent_and_runtime_is_not_owner`; both execute. Its four profile-excluded
binaries are the testkit library, fixture-runner, fixture_ownership and integration_shared_fixture.

Default workspace feature unification and explicit CI features retain `fake_approve` (4 tests),
`fake_flag_workflow` (12), `mock_flag_workflow` (2), and both GetChangePublications tests (1 each).
The explicit-feature testkit suite executes all repaired targets. Real integration executes all
8 flag workflow cases, including fresh authorized durable Blocked reason/state reads. The web
regressions execute within the workspace suites, including the four flag HTTP tests, seven
blocked-publication tests, 15-screen FA/EN/theme matrix, accessibility and preference navigation.
All six production flags remain OFF/NotDelivered; no readiness or approval code changed.

### 4. Actual post-repair checkpoint commands

Cargo checks used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`. Status-only flags reduce
logging, not coverage. Each command's exit code was captured independently.

| Command | Result |
| --- | --- |
| `python3 -m unittest scripts.tests.test_testkit_features scripts.tests.test_workspace` | PASS 2/2 after RED 2 failures |
| `python3 -m unittest discover -s scripts/tests` | PASS 25/25 |
| `cargo nextest run --profile fixture-bootstrap -p testkit --status-level fail` | PASS 2/2 after pre-edit compile failure |
| `cargo nextest run -p testkit --features testkit/fakes,admin/mocks,kernel/mocks --status-level fail` | PASS 166/166 |
| `just test` | PASS 324/324 |
| `cargo nextest run --status-level fail` | PASS 323/323 |
| `cargo nextest run --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --status-level fail` | PASS 324/324 |
| `cargo nextest run --profile integration --status-level fail` | PASS 67/67; shared setup PASS |
| `cargo fmt --check` | PASS |
| `cargo clippy --all-targets --all-features -- -D warnings` | **FAIL**, exit 101; newly enforced worker lints below |
| `cargo deny check` | **FAIL**, exit 1 before and after repairs; advisories FAILED, bans/licenses/sources OK |
| `python3 scripts/check-architecture.py` | PASS |
| `python3 scripts/check-release-features.py` | PASS |
| `python3 scripts/check-design-values.py` | PASS |
| `python3 scripts/check-test-traceability.py --mode partial` | PASS structural partial; actual execution recorded separately |
| `SQLX_OFFLINE=true cargo check --workspace --all-targets --all-features` | PASS |
| `SQLX_OFFLINE=true cargo check --release --locked -p app` | PASS |
| `cargo run --locked -p app -- openapi` (output captured outside repository) | PASS |
| `diff -u docs/openapi.json /tmp/opencode/t467-repair-openapi.json` | PASS; no schema drift |
| `git diff --check` | PASS |

No checked SQL changed; no SQL metadata regeneration or Phase 9 coverage/mutation/E2E work is
claimed. Machine-readable gate exits are retained in `/tmp/opencode/t467-repair-results.json`,
with individual `/tmp/opencode/t467-repair-*.log` files.

**Worker blocker:** restoring the required lint inheritance exposes existing errors in
`crates/worker/src/scheduled.rs`: `must_use_candidate` at line 13,
`missing_errors_doc` at line 23, and `single_match_else` at line 29. The final Clippy summary is
`could not compile worker (lib) due to 3 previous errors`. The manifest repair remains in place;
the policy is not relaxed. A narrow follow-up would add `#[must_use]`, document the propagated
due-candidate lookup error, and use equivalent `if let` handling while retaining per-publication
error handling. Source changes were not made under the explicit manifest-only repair grant.

### 5. Dependency security analysis and exact owner decision proposal

Local records inspected under
`/home/ali/.cargo/advisory-dbs/advisory-db-3157b0e258782691/crates/`:

- `chrono/RUSTSEC-2026-0543.md`: date 2026-09-14, `informational = "unmaintained"`,
  `patched = []`, all versions affected. Locked version **0.4.45**.
- `chrono-tz/RUSTSEC-2026-0555.md`: same date/type/no patched versions/all versions affected.
  Locked version **0.10.4**.

These records describe maintenance risk, **not a reported exploitable vulnerability**. Upstream's
[soft-deprecation announcement](https://github.com/chronotope/chrono/issues/1768) says maintenance
is winding down and recommends Jiff. Crates.io metadata inspected on 2026-11-17 still lists the
locked Chrono versions as newest. There is no compatible version-only update that resolves these
advisories, and upgrading within an unmaintained family would not remove the finding.

Inverse dependency commands executed:

- `cargo tree --locked --workspace --all-features -i chrono`
- `cargo tree --locked --workspace --all-features -e features -i chrono-tz`
- `cargo tree --locked -p app -e normal,build -i chrono`
- `cargo tree --locked -p app -e normal,build -i chrono-tz`
- `cargo tree --locked -p admin -e features -i chrono`

The introducing edges are **admin → chrono** and **admin → chrono-tz → chrono**. Chrono uses
`std`/`alloc`; chrono-tz uses default/`std`. Production consumers reach admin directly from app
and through infra-auth, infra-postgres, infra-sms, web and worker. All-feature/dev contexts also
reach admin through testkit and its adapter/web/worker dev dependents, including infra-system.
There is no separate introducing third-party consumer in the inspected resolved trees.

Source/graph verification locates all Rust Chrono usage in
`crates/admin/src/domain/scheduled_time.rs:3–34`. `ScheduledTime::from_console` parses a local
minute timestamp, resolves the IANA zone, rejects ambiguous/nonexistent times, and converts to
`time::OffsetDateTime`. No Chrono type crosses the public boundary. SaveDraft and SchedulePublish
call it; persisted revisions/publications store timestamptz plus zone text, and the worker executes
the stored instant. JSON parsing already uses `time`. The bounded source audit used graph evidence
plus direct source fallback for missing call relationships; graph completeness is not assumed.

**Alternatives:** maintained `time` (current 0.3.55) is already appropriate for boundary timestamps,
but alone does not supply named IANA-zone resolution. A supplemental timezone library would still
require dependency approval. **Jiff 1.0.0**, released 2026-11-15, is the recommended candidate:
MSRV 1.85 is compatible with pinned Rust 1.98.1, and its MIT license option fits the current policy.
Jiff 0.2.46 is also available. Lockfile entries for Jiff 0.2.39 do not imply active dependency use:
`cargo tree --locked --workspace --all-features -i jiff` and the same command with `--target all`
both report nothing to print. Adding a direct admin dependency still requires approval.

**Proposed decision, not implemented:** authorize a narrowly scoped replacement of Chrono/chrono-tz
inside `ScheduledTime::from_console` with **Jiff `=1.0.0`, `default-features = false`, features
`["std", "tzdb-bundle-always"]`**, subject to compatibility tests and resolved dependency/license
checks. Authorize the corresponding dependency-list update in `plan.md:72–80`, root/admin manifests,
focused tests and reviewable Cargo.lock changes. Keep `time`, public APIs, JSON decoding, schema,
SQLx mappings, approval hashing, Clock injection and worker execution model intact.

The proposal requires:

1. Explicit `TimeZoneDatabase::bundled()` use; no global/system database, filesystem/environment
   fallback or system clock. Lock and review bundled timezone-data version changes.
2. Explicit `to_ambiguous_timestamp(...).unambiguous()` / Reject semantics: Jiff defaults can
   resolve gaps/folds automatically, which would violate the current contract.
3. Differential/characterization coverage for the existing local parser's actual accepted syntax,
   zone aliases/case, unknown/empty zones, bounds and precision. Jiff lookup is case-insensitive;
   do not silently broaden accepted input or canonicalize stored zone bytes. Preserve default
   Asia/Tehran, Berlin DST gap/overlap rejection and strict `utc > now` validation.
4. Preserve original zone text and epoch nanoseconds used in draft hashes. Do not reinterpret
   persisted approved schedules when timezone data changes. Retain overdue authorized execution,
   actual execution attribution, retry/idempotency and exact revision/approval checks.
5. Genuine test-first evidence for new behavior; existing regression tests remain intact. Run
   domain, mock/fake, HTTP, worker and real PostgreSQL scheduling coverage, then all checkpoint
   gates. Resolve any discovered incompatibility with the owner rather than changing requirements.

Documentation verified for this proposed configuration:
[Jiff features](https://docs.rs/crate/jiff/1.0.0/features),
[bundled database](https://docs.rs/jiff/1.0.0/jiff/tz/struct.TimeZoneDatabase.html),
[explicit ambiguity rejection](https://docs.rs/jiff/1.0.0/jiff/tz/struct.AmbiguousTimestamp.html).
The candidate configuration has **not** been added or compiled in this project; implementation
compatibility and a green future dependency gate are not claimed. `plan.md` currently expressly
names Chrono/chrono-tz; the proposal needs explicit owner authorization before remediation.

### 6. Changed files and preserved scope

This repair changes only `crates/testkit/Cargo.toml`, `crates/worker/Cargo.toml`, and this checkpoint
report. Preexisting legitimate work is preserved. No source/test behavior, dependency resolution,
deny policy, constitution, plan, contract or Q01–Q41 value was changed. All 491 task identities and
definitions remain intact; tasks.md is unchanged and T467 remains unchecked. No tests were disabled,
ignored, deleted or renamed. No commit, push, reset, rebase, restore or history rewrite occurred.

### 7. Stop disposition

**Completed within T467:** test-target metadata and worker lint-inheritance repair; all requested
revalidation commands executed; dependency analysis and compatibility proposal recorded.
**Remaining blockers:** cargo-deny unmaintained advisories require approved replacement dependency
and plan reconciliation; full-feature Clippy requires the three narrow worker source lint fixes.
**Next task: T467 remediation after those owner decisions. T468 and Phase 9 remain unauthorized.**

## Historical final disposition — T467 INCOMPLETE; Phase 8 NOT ACCEPTED (2026-11-17)

### 1. Constitutional status

Constitution **v2.0.0**, ratified 2026-11-03 and amended 2026-11-17, contains the exact approved
eight-part **One-time historical acceptance provision — 001-admin-foundation / T467 /
GetChangePublications**. Its text was checked against the approved proposal. The owner separately
authorized this disposition. The temporary Sync Impact Report has now been removed after the
adoption/synchronization review; the normative body and metadata are unchanged. Task authority
now references v2.0.0. AGENTS already gives the constitution precedence; no AGENTS/template edits
are required. Q01–Q41 and strict future test-first obligations remain unchanged.

### 2. Governance verdict

The owner accepted the **historical GetChangePublications exception only** under the exact
v2.0.0 provision. This removes that historical ordering violation as an automatic veto for a
separate checkpoint decision; it does not waive any other gate or automatically complete T467.
The conditional functional/checkpoint acceptance does not take effect because the validation
below has unresolved failures. **T467 is incomplete, not accepted with all gates green.**

### 3. Functional verdict and task evidence

T459–T466 implementation/regression evidence is preserved. AC-ADM-033–036 service-chain tests
remain green on fakes and real adapters: trusted test-only Delivered+Pass can complete
SaveDraft → Preview → Approve → Publish once; degraded/changed evidence preserves OFF/history,
and retries do not duplicate success effects. Real integration includes the fresh authorized
read of the durable Blocked publication identity/state/reason and subsequent recovery.

The web suite passes all four flag HTTP tests, seven blocked-publication tests, the 15-screen
FA/EN/theme matrix, accessibility semantics, preferences, security and progressive-enhancement
regressions. Production evidence remains code-owned NotDelivered for all six capabilities;
seeded production flags remain OFF. Test-only evidence is excluded from the production feature
closure. These positive results establish functional regression evidence, **not final Phase 8
acceptance while required repository/dependency/fixture gates fail**.

Prior genuine RED reasons and GREEN results are preserved below. This final disposition changes
no production code or tests, and claims no new behavioral RED.

### 4. Historical service-level TDD verdict

**GetChangePublications remains NOT service-level TDD-compliant.** Its dedicated mock/fake
tests followed implementation. Earlier HTTP RED does not prove earlier service-level mock/fake
RED. Original file-write calls/timestamps are unavailable; the exact original dedicated-test
invocation cannot be reconstructed; no earlier intended service-level RED is documented.
Later GREEN establishes current behavior, not historical RED ordering. No retrospective RED
was manufactured. The narrow historical acceptance provision is not precedent for future work,
including further changes to this same service.

### 5. Actual final validation commands and results

Cargo validation used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`, except the first default
nextest attempt noted below. `--status-level fail` only reduces output; it does not filter tests.

| Command | Actual result |
| --- | --- |
| `cargo nextest run -p testkit --features testkit/fakes,admin/mocks,kernel/mocks --test mock_flag_workflow --test fake_flag_workflow --test mock_get_change_publications --test fake_get_change_publications` | PASS 16/16, 0 skipped |
| `cargo nextest run -p web --features testkit/fakes,admin/mocks,kernel/mocks` | PASS 80/80, 0 skipped |
| `cargo fmt --check` | PASS |
| `cargo clippy --all-targets --all-features -- -D warnings` | PASS |
| `just test` | PASS 324/324, 0 skipped; expands to nextest with `app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks` |
| `cargo nextest run` | PASS 323/323, 0 skipped on completed rerun |
| `cargo nextest run --profile ci --features app/dev-fakes,testkit/fakes,admin/mocks,kernel/mocks --status-level fail` | PASS 324/324, 0 skipped |
| `cargo nextest run --profile integration --status-level fail` | PASS 67/67, 0 skipped; includes all 8 flag workflow cases; shared setup PASS |
| `cargo deny check` | **FAIL**, exit 1: advisories FAILED; bans/licenses/sources OK |
| `python3 scripts/check-architecture.py` | PASS |
| `python3 scripts/check-release-features.py` | PASS; default/release closure exclusion and negative dev-fakes release check |
| `python3 scripts/check-design-values.py` | PASS |
| `python3 scripts/check-test-traceability.py --mode partial` | PASS structural partial; executed tests recorded separately, not a final traceability claim |
| `SQLX_OFFLINE=true cargo check --workspace --all-targets --all-features` | PASS |
| `SQLX_OFFLINE=true cargo check --release --locked -p app` | PASS |
| `cargo build --locked -p testkit --bin fixture-runner` | PASS |
| `cargo nextest run --profile fixture-bootstrap -p testkit --status-level fail` | **FAIL**, exit 101 during compilation: `testkit::fakes` configured out |
| `python3 -m unittest discover -s scripts/tests` | **FAIL**, 25 tests run, 2 failures, exit 1 |
| `cargo run --locked -p app -- openapi > /tmp/opencode/t467-final-openapi.json` | PASS |
| `diff -u docs/openapi.json /tmp/opencode/t467-final-openapi.json` | PASS, no schema drift |
| `git diff --check` | PASS |

The first `cargo nextest run` attempt omitted the reduced-debug environment and timed out during
compilation after 120 seconds (exit 143); the completed rerun above passed. The first repository
unittest invocation likewise timed out after 120 seconds; its longer rerun produced the two
actual assertion failures below. Neither timeout is behavioral RED or passing gate evidence.
Default/CI/integration profiles select their configured suites; their excluded binaries are
not claimed as executed by those individual commands.

**Unresolved gate failures:**

1. `cargo deny check`: `error[unmaintained]` for `chrono` 0.4.45,
   [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543), and `chrono-tz` 0.10.4,
   [RUSTSEC-2026-0555](https://rustsec.org/advisories/RUSTSEC-2026-0555). The checker reports all
   versions affected and no safe upgrade available. These are unmaintained advisories; no new
   exploit claim is made. Earlier passing deny results are historical, not current acceptance.
2. `test_testkit_features_do_not_create_context_cycles`: assertion
   `fake/application test target fake_approve must declare [[test]] with required-features`.
   The current testkit manifest has no such target declaration. The exact CI fixture-bootstrap
   command independently fails with E0433 (`cannot find fakes in testkit`), including
   `fake_save_draft`, `fake_flag_workflow`, `publication_repository_fake`, `fake_rollback` and
   `fake_get_setting`; the module is gated behind the disabled `fakes` feature. This is a
   compilation/configuration blocker, not an intended behavioral RED.
3. `test_workspace_skeleton_requires_inherited_lints`: `crates/worker/Cargo.toml`,
   `AssertionError: None != True : member must inherit workspace lints`.

Dependency/policy and manifest corrections require separate owner authorization; none were
made or waived in this disposition. The historical TDD exception covers none of these failures.

### 6. Documentation changed and scope integrity

Only `specs/001-admin-foundation/tasks.md`, this checkpoint report, and removal of the temporary
comment in `.specify/memory/constitution.md` are authorized edits for this disposition. Task
authority is aligned to v2.0.0, historical evidence is retained, and the current failures are
recorded explicitly. Production/test/dependency files are preserved from the captured baseline.
No SQL changed; final online SQL metadata regeneration remains Phase 9 work. OpenAPI was
generated outside the repository and compared without modifying `docs/openapi.json`.

### 7. Task markers

T459–T466 remain checked with their recorded evidence. The previously checked but superseded
T467 marker is reopened to `[ ]` because its all-green condition is false. All 491 task IDs and
task definitions are preserved. T468–T491 remain unchecked.

### 8. Phase 8 disposition

**PHASE 8 NOT COMPLETE — T467 INCOMPLETE.** Functional regressions pass and the narrow historical
TDD exception is accepted, but dependency policy, repository checks and fixture-bootstrap
compilation block checkpoint acceptance. No new implementation task is marked complete.

### 9. Phase 9 boundary and next action

Next task: **T467 blocker remediation, requiring separate authorization**. T468 has not started
and is not authorized. Phase 9 still owns full-console composition, final SQL metadata freshness,
dual-backend browser/axe and physical-device evidence, final traceability/coverage and release
readiness obligations. Passing Phase 8 Rust tests does not satisfy those future gates or deliver
any optional capability.

### 10. Git and final integrity status

The existing uncommitted implementation and tests are retained. No commit, push, tag, reset,
restore, rebase, staging or history rewrite was performed. Hash comparison against the captured
687-file baseline confirms only the three authorized documents changed. All 491 task IDs and
definitions are identical; only T467's checkbox changed. The constitution differs from the
adopted baseline only by temporary comment removal, and its approved normative block is exact.
The prior checkpoint body is retained verbatim under its historical heading. `git diff --check`
passes. The working tree remains dirty with the previously authorized implementation work.

## Historical checkpoint — implementation verified; TDD deviation required owner disposition (2026-11-17)

### 1. Tasks completed

T464 web remediation is implemented and verified. T459–T466 acceptance regressions and all
T467 checkpoint commands are green. **Strict T467 completion is not claimed:** the new
read-service mock/fake tests were written after its implementation, contrary to the required
test ordering. The preceding HTTP RED is real, but does not establish that missing ordering.
The owner must disposition this process deviation. T468 has not been started.

### 2. Evidence: task · test · RED reason · GREEN

- T464 · `web::publication_blocked` · initial five tests failed on the intact implementation:
  missing `article.publication-status`, absent `Vary: HX-Request`, empty rejection body, and
  revoked access incorrectly returned 422. Final suite: **7/7 passed**.
- T464 · `rejected_publish_renders_localized_accessible_422_with_specific_reason` · follow-up
  RED: missing publish-form `lang`; separate run: status left 422, expected 409 for stale
  revision. GREEN: localized 422 for unavailable prerequisites, localized 409 for stale
  conflicts; approval identity, urgent selection, locale/theme/viewport carried safely.
- T464 · `change_page_reads_actual_flag_value_and_rejects_unrelated_publication` · RED:
  live text left `false`, expected `true`; after live-read correction, unrelated publication
  returned 200, expected 404. GREEN: actual application-service flag read and publication/change
  identity check. The ON value is an isolated synthetic read fixture, not production enablement.
- T464 · `rejected_post_preserves_persisted_blocked_reason_and_identity` · RED: missing
  `[data-blocked-reason]`. GREEN: full-page and HX rejection responses include the stored
  Blocked explanation and publication ID, preserve OFF/history, and emit no Published audit.
- T464 · new `mock_get_change_publications` and `fake_get_change_publications` · regression
  verification, **no preceding service-level RED claimed** · 2/2 passed. The read-only service
  authorizes current session/admin and uses existing `PublicationRepository::for_change`.
- T463/T464 · `real_scheduled_flag_block_is_durable_and_retries_after_evidence_recovers` ·
  fresh authorized PostgreSQL application read confirms the same publication ID, Blocked state
  and `CapabilityNotDelivered` reason after failed execution; OFF/history preserved, recovery
  commits once. The first fresh read correctly rejected an expired session after a 200-day
  clock advance; fixture now inserts a fresh authenticated session. This was a setup error,
  not behavioral RED. Flag integration suite: **8/8 passed**.
- T460–T464 · fake/mock flag workflow plus real service-chain acceptance · all pass in final
  workspace/integration runs; successful acceptance still uses SaveDraft → Preview → Approve
  → Publish, not seeded approvals. Production registry remains immutable/all NotDelivered,
  and production-seeded flags remain all six OFF. Controlled evidence remains test/`mocks`-only;
  the production app dependency-closure check excludes mocks/fakes/dev-fakes/testkit.

### HTTP and localized explanation contract

Fresh authorized Change GET discovers persisted Blocked requests through the application read
service; explicit publication IDs must belong to that change. Initial pre-admission rejection
has no invented publication row. Existing Blocked records retain their persisted reason and
identity, including when the rejected POST is re-rendered. The page reads the live flag value
through `ListFlags`, rather than hard-coding OFF.

Rejection pages have nonempty HTML, a named `role="alert"` component, the unchanged-state
message, `Cache-Control: no-store` and `Vary: HX-Request`. HX responses are fragments and ordinary
requests remain usable without JavaScript. Authentication, authorization and CSRF errors retain
their rejection behavior; stale conflicts retain 409. Missing explicit urgent confirmation
is form validation (422). JSON/problem routes are unaffected and their regressions pass.

Both console Fluent files contain the following keys with console/shell metadata:

| Key | English | Persian |
| --- | --- | --- |
| `publication-error-title` | Publication could not be completed | انتشار انجام نشد |
| `publication-blocked-not-delivered` | This capability has not been delivered yet and cannot be enabled. | این قابلیت هنوز ارائه نشده است و امکان فعال‌سازی آن وجود ندارد. |
| `publication-blocked-failed` | The prerequisites for enablement have not passed verification. | پیش‌نیازهای فعال‌سازی با موفقیت تأیید نشده‌اند. |
| `publication-blocked-unknown` | The enablement prerequisites could not be verified. | وضعیت پیش‌نیازهای فعال‌سازی قابل تأیید نیست. |
| `publication-blocked-stale` | The reviewed evidence is no longer valid. The change must be reviewed and approved again. | اطلاعات بررسی‌شده دیگر معتبر نیست. لازم است تغییر دوباره بررسی و تأیید شود. |
| `publication-unchanged` | The current state has not changed. | وضعیت فعلی تغییری نکرده است. |
| `publication-blocked-generic` | Publication is blocked because the required prerequisites are unavailable. | انتشار به دلیل فراهم نبودن پیش‌نیازهای لازم مسدود شده است. |

Persisted typed mappings: CapabilityNotDelivered → not-delivered;
InvalidatedApproval/StaleBaseline/EvidenceUnavailable → stale; PrerequisiteUnavailable → generic.
There are no persisted Failed/Unknown reason variants; none were invented. Typed readiness
mapping covers Failed/Unknown separately, but the production HTTP source is always NotDelivered.
Historical preview evidence is not used to pretend the current production evidence is Failed
or Unknown. The initial new HTTP test expectations that did so were corrected before GREEN;
they are not claimed as Failed/Unknown production HTTP coverage. Real/fake application-service
transition tests exercise those states. No raw error/debug/database messages are rendered.

### 3. Files changed by crate in this web remediation

- `admin`: `src/application/get_change_publications.rs`, `src/application/mod.rs`,
  `src/domain/flag_readiness.rs` (shared pure typed status calculation).
- `web`: `src/console/changes.rs`, `templates/partials/publication_status.html`,
  `locales/{en,fa}/console.ftl`, `tests/publication_blocked.rs`.
- `testkit`: `tests/{mock,fake}_get_change_publications.rs`.
- `infra-postgres`: `tests/integration_flag_workflow.rs`, `tests/support/{flags,settings}.rs`.
- Reports: this file and `specs/001-admin-foundation/tasks.md`. Earlier Option C/flag changes
  are preserved; no specification, contract, history, commit or push changes.

### 4. Final checkpoint command results

Build environment: `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`.

| Command | Result |
| --- | --- |
| `cargo fmt --check` | PASS |
| `cargo clippy --all-targets --all-features -- -D warnings` | PASS |
| `cargo nextest run -p web --features testkit/fakes,admin/mocks,kernel/mocks` | 80/80 PASS |
| `just test` | 324/324 PASS |
| `cargo nextest run --profile integration` | 67/67 PASS |
| `cargo deny check` | PASS: advisories/bans/licenses/sources; nonfatal duplicate/unused-wrapper warnings |
| `python3 scripts/check-architecture.py` | PASS |
| `python3 scripts/check-release-features.py` | PASS |
| `python3 scripts/check-design-values.py` | PASS |
| `python3 scripts/check-test-traceability.py` | partial PASS (structural evidence; executed tests above) |

The web run includes the 15-screen FA/EN/light/dark/system matrix, all four flag HTTP tests,
accessibility semantics, preference navigation, CSRF/authentication and progressive-enhancement
regressions. Browser/axe and physical-device acceptance are Phase 9 obligations, not claimed here.
No checked SQL changed; no SQL metadata regeneration was required for this scope.

### 5. Deviations

The new read-service mock/fake tests followed implementation instead of preceding it. This
cannot be retroactively turned into genuine RED. HTTP tests preceded the production web/read
projection changes. Setup failures (including omitted test features on one narrow invocation)
and test-fixture expectation corrections are explicitly excluded from RED evidence.

### 6. Open questions / blockers

Owner disposition of the test-ordering deviation is required before treating T467 as strictly
complete. All executed functional/checkpoint gates pass; no remaining observed functional
blocker in the authorized remediation scope. Existing checked task boxes alone do not waive
this outstanding process requirement or constitute owner acceptance.

### 7. Next task

T467 acceptance disposition. T468 remains the next implementation task and is **not authorized**.
Phase 9 still owns full serve composition, final SQL metadata freshness, dual-backend browser/
axe verification, release gates and device evidence. No optional capability is declared delivered.

## Historical owner acceptance review — checkpoint NOT accepted at that time

This historical review superseded the completion claims below. The earlier command results remain
historical evidence, but do not establish complete acceptance. Task specification and
checkboxes were left unchanged during this review; the `[X]` states for T460–T464 and T467
must not be treated as accepted completion.

- T459 and the owner-approved GET + per-flag draft form work (T465/T466) retain their evidence.
- T460–T462 are incomplete: Ready tests construct and persist previews/approvals directly.
  PreviewEvidence has no capability input (`preview.rs:38–47`); flag Preview hard-codes
  NotDelivered (`:220–239`), Approve rejects Ready (`approve.rs:133–139`), and Publish uses
  the approved report as current readiness (`publish.rs:129–159`). This does not satisfy
  the same-service-workflow requirement in tasks.md:829–835 or application-ports.md:177–181.
- T463 is not fully verified as worded: the fixture manually composes real adapters and
  checks OFF/history/cardinality, but does not exercise app composition or verify immutable
  registered readiness/provenance before testing. Existing schema immutability tests are
  useful separate evidence, not proof of every T463 preparation requirement.
- T464 is incomplete: Unknown/Failed reports and approvals bypass Preview/Approve; the
  rejection tests do not re-read the persisted explanation through authorized GetChange.
  FR-019 requires an explanation without live change (spec.md:556–557). Existing publication
  blocks must retain durable reason/revision (data-model.md:85–97), and blocked finalization
  must persist reason and audit (:113–125). Whether initial constructor-level rejection must
  create a blocked request needs owner resolution; absence of a row does not waive the
  requirement. Publish's reached Blocked branch writes a block then returns Err and rolls
  back (`publish.rs:236–240,282–285`); runtime reachability of that branch was not demonstrated.
- A fresh GetChange can retrieve the persisted NotDelivered preview, but flag rendering is
  static NotDelivered and the rejected publish POST returns empty 422 (`changes.rs:377–379`).
  Distinct Failed/Unknown explanation and durable blocked-response acceptance are unproven.
- T467 cannot close while these requirements remain unverified/incomplete.

### Review execution evidence

- Added test-only `registered_flag_service_path_cannot_consume_delivered_pass_fixture`:
  pure Delivered+Pass evaluates Ready, but the actual SaveDraft → Preview → Approve → Publish
  path cannot consume it and ends PrerequisiteUnavailable, OFF unchanged, no Published audit.
  Narrow run: 1/1 passed. This is a limitation diagnostic, not Ready acceptance GREEN.
- Strengthened web POST assertions and added security/current-admin tests: missing/wrong
  CSRF, absent context, wrong/absent origin, noncanonical keys, deactivated admin and revoked
  session; exact change redirect, revision attribution/baseline, no approval/publication,
  unchanged live versions/history. Narrow flags run: 4/4 passed.
- Full affected-crate suites: `cargo nextest run -p web -p testkit --features
  testkit/fakes,admin/mocks,kernel/mocks`: 228/228 passed. `cargo fmt --check` and affected-crate
  all-targets Clippy with `-D warnings`: passed. Integration/full-workspace gates were not rerun.
- No behavioral RED claimed for review-only tests. Initial web test compilation errors
  (wrong version accessor and missing await on Clock) were corrected as setup errors.
- Review changes only: `crates/web/tests/flags.rs`, `crates/testkit/tests/fake_flag_workflow.rs`,
  and this checkpoint report. No production fixes, specification changes, commits or history edits.

### Required next step

Owner authorization for a named test-first flag-readiness correction: test-only typed evidence
must reach the same service assessment core; production stays bound to all-NotDelivered
registry; Approve and Publish must assess/compare trusted current evidence. No runtime/admin
override or new readiness port. Add exact-review/history/audit/retry cases plus changed/failed/
unknown evidence rejection. Resolve initial-rejection persistence semantics and close the
T463/T464 evidence gaps. Resume at T460 acceptance correction, not T468.

## Owner-authorized test correction (2026-11-16) — evidence

Superseded historical behaviour (kept for the record, no longer an executable expectation):
the diagnostic `registered_flag_service_path_cannot_consume_delivered_pass_fixture` and the
older versions of `unbuilt_capability_cannot_be_enabled_by_flag` and
`real_flag_workflow_preserves_off_and_history_when_readiness_blocks` expected Preview to yield
`NotDelivered` and Approve to *succeed*; the diagnostic passed 1/1 in that form.

Corrected expectations: Approve of a `NotDelivered` flag enablement returns
`PrerequisiteUnavailable`; no approval persisted (fake store, and a fresh PostgreSQL pool
`SELECT COUNT(*) FROM change_approvals` == 0); no Approved/Published audit; no publication;
live flag OFF; version and history unchanged (`assert_rejected_without_effects`).

- RED (approve.rs guard temporarily removed = old implementation approving `NotDelivered`):
  `cargo nextest run -p testkit --features testkit/fakes,admin/mocks,kernel/mocks --test fake_flag_workflow`
  -> 2 passed, 2 failed: `registered_flag_service_path_cannot_consume_delivered_pass_fixture`
  (fake_flag_workflow.rs:111) and `unbuilt_capability_cannot_be_enabled_by_flag` (:448):
  `called Result::unwrap_err() on an Ok value: Approval { ... readiness: Some(NotDelivered) }`.
  `integration_flag_workflow`: `real_flag_workflow_preserves_off_and_history_when_readiness_blocks`
  failed at integration_flag_workflow.rs:56 with the same message (2 passed, 1 failed).
- GREEN (guard restored, `crates/admin/src/application/approve.rs`): fake+mock flag workflow 6/6;
  integration_flag_workflow 3/3.
- Gates rerun after the correction: `cargo fmt --check` ok; clippy `-D warnings` clean;
  `just test` 305/305; `cargo nextest run --profile integration` 62/62; `cargo deny check` ok;
  check-architecture, check-release-features, check-design-values, check-test-traceability pass.

Still open (checkpoint remains NOT accepted; no T467 claim):
1. No service path can produce a `Ready` flag approval: Preview hard-codes `NotDelivered`
   and Approve rejects `Ready` (`InvalidValue`). The required successful SaveDraft -> Preview
   -> Approve -> Publish application-service acceptance test therefore cannot be written
   without production changes (typed evidence reaching the same assessment core, production
   bound to the all-`NotDelivered` registry, no override, no new port).
2. Publish passes `approval.approved_report()` as the current report, so the Publish-level
   regression for a previously valid approval whose trusted evidence later changes
   (Failed/Unknown/NotDelivered/stale-mismatch) cannot yet be expressed; existing Publish
   tests only seed approvals whose own report is already blocked.
3. T463/T464 gaps listed in the review above remain.

## Option C implementation — service-owned trusted readiness evidence (2026-11-16/17)

Design: `crates/admin/src/domain/flag_readiness.rs` adds `CapabilityEvidenceSource` (registered
static, all six launch flags NotDelivered; snapshot taken before the transaction),
`CapabilitySnapshot::{assess, current_report, fresh_report}` and the test/`mocks`-only
`ControlledCapabilityEvidence`. `PreviewReport::matches_review` and `Approval::eligibility`
compare the approved report with the freshly assessed one; `create_verified` checks flag
readiness before eligibility (degraded evidence -> `PrerequisiteUnavailable`, semantic or
provenance change while still Ready -> `StaleRevision`). Production composition (web
`changes.rs` x4 sites, `app/src/worker.rs`) uses `registered()`; no input, env var or admin
field can change it. `admin` `mocks` is a dev-dependency of `infra-postgres` only.

RED (intact implementation, plumbing field only), `fake_flag_workflow`: 6 passed, 4 failed —
`service_chain_enables_flag_with_trusted_delivered_pass_evidence` (Some(NotDelivered) vs
Some(Ready)); `evidence_degrading_after_approval_blocks_publish_and_keeps_flag_off`,
`changed_semantic_evidence_provenance_invalidates_approval`,
`stale_revision_or_baseline_after_approval_cannot_enable_flag` (setup Approve returned
`PrerequisiteUnavailable`). Blocked persistence RED:
`scheduled_flag_block_is_durable_and_retries_after_evidence_recovers` — left `Pending`, right
`Blocked`. (The PostgreSQL counterpart `real_scheduled_flag_block_is_durable_and_retries_after_evidence_recovers`
was added after the fix and has no separate red run.)

GREEN: the acceptance chain SaveDraft -> Preview -> Approve -> Publish succeeds with controlled
Delivered+Pass (one live effect, history 2, one Approved and one Published audit, identical retry
idempotent) on fakes and real PostgreSQL; the same chain refuses all six production
NotDelivered capabilities; Failed/Unknown/NotDelivered after approval, semantic/provenance
change, stale revision/baseline are rejected with live OFF; scheduled path rechecks at schedule
and run time; a blocked publication is persisted and retries after recovery.

Gates: `cargo fmt --check` ok; clippy `-D warnings` clean; `just test` 314/314;
`cargo nextest run --profile integration` 67/67; `cargo deny check` ok; check-architecture,
check-release-features, check-design-values, check-test-traceability pass.

Still open: T464 web gaps — GetChange re-read of the persisted blocked explanation and the
empty 422 body for a rejected publish POST (`crates/web/src/console/changes.rs:304`); owner
review. Checkpoint NOT claimed; T468 not started.

## Historical checkpoint report (completion claim superseded)

## 1. Tasks completed
T459–T466 (verification/regression + one TDD pair); T467 checkpoint executed (all gates green).

## 2. Evidence (task · test · red reason · green)
- T459 · six_launch_flags_start_off, flag_enablement_requires_delivered_passing_evidence, flag_repository_fake contract, seed fake/mock, list_flags fake/mock; integration: flag_repository_contract_postgres, flag_schema_rejects_unknown_keys_and_cross_subject_versions, runtime_cannot_rewrite_registry_policy_or_version_history, registry_seed_and_draft_commit_with_audit_or_not_at_all · regression (task-defined), no manufactured red · all pass
- T460 · mock_flag_workflow (2 tests) · regression on existing services · 2/2
- T461 · fake_flag_workflow (flag_changes_use_versioned_review_and_history, failed_or_unknown_health_blocks_enablement, unbuilt_capability_cannot_be_enabled_by_flag) · regression · 3/3
- T462 · preview/approve/publish/rollback fake+mock suites + new flag tests · 28/28
- T463/T464 · infra-postgres `support/flags.rs`, `integration_flag_workflow` (real_flag_workflow_preserves_off_and_history_when_readiness_blocks, ..._unknown_..., ..._failed_...) · regression · 3/3
- T465/T466 · web `flags.rs` (flag_register_shows_six_off_states_and_truthful_readiness, flag_draft_form_saves_enable_proposal_through_review_path) · RED: GET/POST `/console/flags*` returned 404, expected 401 (route absent) · 2/2; US5 matrix now includes `Screen::Flags` (15 screens), web suite 70/70

## 3. Files changed by crate
- web: src/console/{flags.rs (new), mod.rs}, templates/console/flags.html, templates/partials/flag_row.html, locales/{en,fa}/console.ftl, tests/flags.rs (new), tests/support/screens.rs
- testkit: tests/{fake,mock}_flag_workflow.rs (new)
- infra-postgres: tests/support/flags.rs, tests/integration_flag_workflow.rs (new)
- specs/001-admin-foundation/tasks.md: T459–T467 ticked. No admin/kernel/app production change.

## 4. Checkpoint results
- cargo fmt --check ✓ · clippy all-targets all-features -D warnings ✓ · `just test` 302/302 ✓ · `cargo nextest run --profile integration` 62/62 ✓ · cargo deny check ✓ (advisories/bans/licenses/sources ok) · check-architecture ✓ · check-release-features ✓ · check-design-values ✓ · check-test-traceability partial ✓

## 5. Deviations / observations
- T460–T462, T464 are regression-style per task text; no production change, no manufactured red.
- Preview always yields NotDelivered for flags and Approve rejects Ready flag reports (InvalidValue): no service path to a Ready flag. Ready paths are exercised by seeding PreviewReport(Ready)+Approval directly. Owner decision needed when the first capability is delivered.
- Publish blocked for flags is rejected in `PublicationRequest::new_immediate` before persistence: no publication row, nothing to persist as blocked reason.
- Register shows static not-delivered health (ListFlags exposes no readiness); no CSS added for flag rows (no new visual values).
- Owner chose scope "GET + per-flag draft form" (POST `/console/flags/{key}/drafts`, boolean true, redirect to change detail).
- Disk exhaustion during session: deleted regenerable `target/debug`; builds use `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0`.
- Phase 9 obligations unchanged: T468/T469 app serve composition, preferences router, cookie policy, CsrfContext installation; T472–T482 Playwright/axe.

## 6. Next task ID
T468 (not started).
