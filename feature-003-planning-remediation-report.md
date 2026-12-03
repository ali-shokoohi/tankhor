# Feature 003 — planning remediation review

The [revised ledger](specs/003-wallet-payments-ledger/tasks.md) is ready for owner review as an execution plan. No implementation task has started. The [original review](feature-003-pre-implementation-review.md) remains the record of the 79-task baseline, including the observed checker failure. The checker has not been changed or demonstrated to pass.

| Finding | Revised disposition | Evidence needed during implementation |
|---|---|---|
| C1 | T002 → T003; T087. Explicit 003 dispatch and negative fixtures precede workspace changes. | Run partial, reject missing evidence, run final-open with T001–T086 evidenced, then completed final. Explicit 001/002 final runs must still pass. |
| C2 | [Planned trace matrix](specs/003-wallet-payments-ledger/tasks.md#planned-trace-matrix); T027–T028 → T032/T036; T048–T050 → T052/T054. | Owner-scoped balance from independent postings; stale price or unconfirmed garment causes zero debit or registration. Actual generation and selection journeys remain with 005/007/010. |
| B1 | T006–T007 cover the generated mock, sequence, system and PG `CoordinatedIds` wrapper. | Fake contract first, actual delegate/exhaustion behavior without a financial-ID barrier, real contract and all affected PG test targets compiling. |
| B2 | Storage checkpoints at T016, T018, T024, T047, T058 and T070, repeated at T084. Grouped service suites have explicit closing boundaries. | Fresh online prepare, reviewed metadata, online freshness, locked offline workspace/all-target/all-feature build and restricted PG suites before advancing. |
| B3 | T004–T005 assign shared registration and feature ownership. Parallel markers now cover only disjoint driver files. | Assert both actual workspace members, intended edges, exports, target/feature discovery and execution. Register actual files, one writer; no excluded RED targets. |
| B4 | T037–T038 before T040. Both projects and the launcher must select the tests. | Per-case published offer and controlled verification; worker turn; committed vs rolled-back observation through a private same-process fake-store channel or a separate restricted reader of that test's real clone. |
| O1 | T033–T034 service/worker; T035–T036 HTTP; T039–T041 forms and actual browser. | A PG race proves one credit; HTTP proves what untrusted returns do; only a closed page, zero return hints and reopened history prove AC-WAL-2 in the browser. |
| A1 | T028/T031/T033–T034 and T048–T050/T052. | For both 100 and 101, present → original receipt unchanged; absent → one committed credit. For a debit of 12 from 20: replay A → same receipt and 8; new B → refusal, zero new snapshot/debit/registration/outbox. |
| A2 | T060–T065, T076–T079, T086–T087. | Anonymous pending settlement, synthetic definitive failure and payout parsing have separate evidence. Close no support gate merely because these pass. |

## Read-only analysis result

The analyze prerequisite selected `specs/003-wallet-payments-ledger` with spec, plan and tasks present. There were no configured extension hooks. The comparison found planned coverage for all 24 buildable keys from the original inventory: 14 FR-WAL, 2 FR-CON, the financial portions of 4 FR-IDN and SC-001–004. AC-WAL-1–3 and GR1–4/GR9 have named local observations and implementation IDs. SC-005's 14 real beta days, legal/accounting sign-offs and real downstream integrations are outside this coverage count. No new critical planning issue, unmapped buildable requirement or material duplication was identified in this review.

The MVP is T001–T041: an isolated pack/custom purchase, repeat verification, a worker operating without a browser and reopened history showing exactly one credit. Feature-wide acceptance is T087, after all four stories. Document checks found 87 contiguous unchecked IDs, correct story labels, paths on every row, 18 parallel driver rows, and resolving local links/anchors in all three changed planning files. Whitespace and diff checks passed. A comparison against the pre-edit feature directory found changes only to `tasks.md`, `quickstart.md` and `test-ownership.md`. No checker, build, fixture or payment behavior was exercised in this remediation.

## Limits and decision

- **G1:** What merchant-scoped lookup or safe resubmission is supported after a possibly accepted dispatch with no saved Authority? Pending an answer on retention, conflicts and absence, keep the original order unresolved, including at deletion.
- **G2:** Which authoritative server result and correction window under manual verification exclude later success? Until documented, no ZarinPal negative releases a pending balance for forfeiture.
- **G3:** How are transactions allocated to payouts, including split/reversed cases, gross/net fees, period cutoff, timezone and late lines? Until documented, parsed payouts are observations; an unmatched line is a discrepancy and authorizes no credit.

No further product decision is needed to plan the supported work. Starting T001 requires separate owner authorization and disposition of the reviewer checklist gate (22 open financial-integrity items). This review grants neither.
