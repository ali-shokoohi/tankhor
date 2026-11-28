# Admin Foundation engineering index

**Where to resume:** there is no unchecked task in Feature 001. New implementation needs a separately authorized scope. The [final acceptance table](../evidence/phase9-final-groups.md#t491--final-foundation-acceptance) records 25 mandatory gate invocations passing, followed by a second successful final trace check on the checked T491 inventory. The [external acceptance worksheet](../checklists/acceptance.md) still needs actual physical-device, assistive and design-owner observations. Product release is blocked. Production restore remains **CLOSED**; restore Test X needs independent WORM infrastructure.

## Find a procedure

OpenCode discovers these `SKILL.md` files from this project's `.opencode/skills/`. Mention the directory name after `@` to select one explicitly. The existing [Spec Kit commands](../../../.opencode/commands) serve a different purpose.

| If the job is… | Start here |
|---|---|
| Establish scope, TDD order, authority or sign-off | [tankhor-session](../../../.opencode/skills/tankhor-session/SKILL.md) |
| Change a Rust port, service interactions or shared contract | [tankhor-ports](../../../.opencode/skills/tankhor-ports/SKILL.md) |
| Diagnose fixture refusal, write checked SQL, verify transactions | [tankhor-postgres](../../../.opencode/skills/tankhor-postgres/SKILL.md) |
| Diagnose OTP, enrollment, factor verification, access or recovery | [tankhor-access](../../../.opencode/skills/tankhor-access/SKILL.md) |
| Prepare, approve, publish, schedule or roll back a setting/flag | [tankhor-safe-changes](../../../.opencode/skills/tankhor-safe-changes/SKILL.md) |
| Attribute a committed action or investigate incomplete historical evidence | [tankhor-audit](../../../.opencode/skills/tankhor-audit/SKILL.md) |
| Reproduce a signed browser journey, isolation or teardown problem | [tankhor-browser-fixtures](../../../.opencode/skills/tankhor-browser-fixtures/SKILL.md) |
| Diagnose FA/EN, keyboard, contrast, reflow, CSP or Swagger | [tankhor-console-a11y](../../../.opencode/skills/tankhor-console-a11y/SKILL.md) |
| Distinguish operator intent, coordinator evidence, grant and maintenance proof | [tankhor-restore](../../../.opencode/skills/tankhor-restore/SKILL.md) |
| Evaluate coverage, traceability, image or release evidence | [tankhor-quality-release](../../../.opencode/skills/tankhor-quality-release/SKILL.md) |

## Task coverage map

Expand the first column of each detailed table inclusively. Each task belongs to **one lesson row in a maintained document**; the links in that row are supporting sources, not further assignments. The [ledger](../tasks.md) remains authoritative.

| Phase | IDs | Count | Primary lesson rows |
|---|---|---:|---|
| 1 Workspace, fixtures and CI | 001–032 | 32 | [Environment and ownership](01-02-foundations.md) |
| 2 Kernel and web/API foundations | 033–104 | 72 | [Ports, composition and HTTP](01-02-foundations.md) |
| 3 Secure Console entry | 105–274 | 170 | [Identity to authenticated session](03-access.md) |
| 4 Inspect and prepare settings | 275–365 | 91 | [Registry, impact and draft review](04-06-changes.md) |
| 5 Publish, schedule and roll back | 366–408 | 43 | [Transactional publication](04-06-changes.md) |
| 6 Investigate history | 409–438 | 30 | [Audit and redaction](04-06-changes.md) |
| 7 Bilingual accessible Console | 439–458 | 20 | [Presentation contracts](07-09-verification.md) |
| 8 Disabled capabilities | 459–467 | 9 | [Readiness and T467 disposition](07-09-verification.md) |
| 9 Executable acceptance and gates | 468–491 | 24 | [Fixtures, browser and release evidence](07-09-verification.md) |

## Operator and evidence shelves

- **Authority:** [source registry](../../../docs/README.md), [constitution](../../../.specify/memory/constitution.md), [spec](../spec.md), [plan](../plan.md), [data model](../data-model.md), [contracts](../contracts/), [research](../research.md). The [requirements checklist](../checklists/requirements.md) measures specification quality.
- **Human runbooks:** [pinned tools, protected configuration, ten defaults and six OFF flags](../../../docs/development.md); [guarded validation](../quickstart.md); [database ownership and cleanup](../contracts/integration-fixtures.md).
- **Recorded evidence:** [US1](../../../T274-COMPLETION-REPORT.md), [publication](../../../phase-5-t408-checkpoint.md), [audit](../../../phase-6-t438-checkpoint.md), [presentation](../../../phase-7-t458-checkpoint.md), [T467](../../../phase-8-t467-checkpoint.md), [T474](../evidence/t474-webauthn.md), [J5](../evidence/t475-j5.md), [dialog](../evidence/t476-dialog-focus.md), [final disposition](../evidence/phase9-final-groups.md#t491--final-foundation-acceptance). Read failed checkpoints chronologically, including their later dispositions.
- **Provenance:** available project session messages for Phase 5 publication, Phase 6 audit and T460 `NotDelivered` corrections helped locate decisions; the repository sources above support the claims here. This is not a complete archive of chat sessions. The [Persian handoff](../../../TANKHOR_HERMES_HANDOFF.md) preserves a dated investigation.

## Three lookup drills

1. **Early — changing transaction ownership:** open *Ports*, find `unit_of_work_contract`, compare the fake and PostgreSQL runners, then use *PostgreSQL* for the restricted connection. The same contract must actually run on both adapters. Compare the T104 feature-selected counts in the ledger.
2. **Middle — rollback collides with an earlier change:** open *Safe changes*, follow `Rollback` to the PostgreSQL driver and the [J5 result](../evidence/t475-j5.md). Check the operation ID/retry and distinct new draft; use *Audit* to distinguish the rollback draft from publication. Landing on a version URL after POST is a symptom, not a SQL diagnosis.
3. **Late — second real browser test fails at bootstrap:** open *Browser fixtures*, reproduce with two tests in one project, trace the per-test database clone and run the unfiltered real project. Compare final 6/6 with earlier single-case passes. Continue to *Quality and release* for release questions; Chromium cannot fill the physical-device rows.

## Maintaining this map

Run the following **documentation-only** check from the repository root after editing a range. It compares the expanded lesson rows, in order, to the actual checked ledger. A duplicate plus a compensating omission cannot pass by preserving the total count.

```sh
python3 - <<'PY'
from pathlib import Path
import re
feature = Path('specs/001-admin-foundation')
ledger = re.findall(r'^- \[X\] T(\d{3})\b', (feature/'tasks.md').read_text(), re.M)
mapped = []
for page in sorted((feature/'knowledge').glob('[0-9]*.md')):
    for first, last in re.findall(r'^\| T(\d{3})(?:–T(\d{3}))? \|', page.read_text(), re.M):
        mapped.extend(range(int(first), int(last or first) + 1))
assert mapped == list(map(int, ledger)) == list(range(1, 492))
print('491 primary assignments, ordered and unique')
PY
```

**Documentation validation:** the map had 152 lesson rows. With OpenCode `v2.3.2`, a project-scoped read-only `GET /api/skill` returned all ten IDs with matching names, descriptions and paths under this checkout; the file/frontmatter checks were separate. Local links and heading anchors, Rust test target paths, source names, and the three lookup routes above were checked against the repository. `python3 -m unittest discover -s scripts/tests -p test_development_docs.py -v` passed (1/1), as did `git diff --check`. Engineering commands in the skills are procedures for future authorized work. The 25 engineering gates were **not** rerun during this documentation review.
