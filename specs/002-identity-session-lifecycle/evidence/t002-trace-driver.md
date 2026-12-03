# T002 — Drive the Feature 002 traceability checker

- Revision: `059f977421dfe4f858b07c23c675ade2958625be` plus the T001 evidence and T002 tests.
- Trace: T002 → T003, planned 002 requirements/ports/services and T086 checkpoint; 001 final behavior is a separate regression.
- Driver (Python unittest, temporary synthetic repositories, no database or application): `python3 -m unittest discover -s scripts/tests -p test_traceability.py -v`.
- First execution exited 1. Ten test methods ran. All three pre-existing Foundation methods passed. Seven new identity methods reached the existing checker and errored (nine error reports including subtests): it used the 001-only `contracts/application-ports.md` for the actual 002 document layout and raised `FileNotFoundError`. The test fixtures supplied the approved 002 files. This is an executed checker-interface RED, not a setup failure or evidence that any 002 inventory assertion has passed.
- T002 supplies the drivers; green is owned by T003.
