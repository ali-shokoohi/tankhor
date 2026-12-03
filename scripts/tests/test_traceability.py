"""Feature 001 and Feature 002 traceability gates."""

import importlib.util
from pathlib import Path
import tempfile
import subprocess
import sys
import unittest

from traceability_fixture import fixture, put

ROOT = Path(__file__).resolve().parents[2]
CHECKER = ROOT / "scripts/check-test-traceability.py"


def load_checker():
    spec = importlib.util.spec_from_file_location("traceability_checker", CHECKER)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class TraceabilityTest(unittest.TestCase):
    def test_final_verifies_before_t491_is_checked(self):
        checker = load_checker()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            feature = fixture(root, complete=True)
            path = feature / 'tasks.md'
            pending = path.read_text().replace('[X] T491', '[ ] T491')
            path.write_text(pending)
            self.assertEqual(checker.check(root, feature, 'final'), [])
            for mutation in (pending.replace('[X] T490', '[ ] T490'),
                             pending.replace('- [ ] T491 Setup: fixture checkpoint', ''),
                             pending.replace('| Clock | T004 | T005 | T006 | T008 | T009 |', '')):
                path.write_text(mutation)
                self.assertTrue(checker.check(root, feature, 'final'))

    def test_playwright_driver_requires_active_named_registration(self):
        checker = load_checker()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            feature = fixture(root)
            tasks = feature / 'tasks.md'
            tasks.write_text(tasks.read_text().replace('scripts/tests/driver.py', 'e2e/focus.spec.ts'))
            test = "test('driving_test', async ({page}) => { await page.title(); });"
            for source in ['// ' + test, '/* ' + test + ' */', 'const text = `'+test+'`;',
                           test.replace('test(', 'test.skip('), test.replace('driving_test', 'other')]:
                put(root, 'e2e/focus.spec.ts', source)
                self.assertIn('T001: driving test symbol missing: driving_test', checker.check(root, feature, 'partial'))
            put(root, 'e2e/focus.spec.ts', test)
            self.assertEqual(checker.check(root, feature, 'partial'), [])

    def test_traceability_checker_rejects_implementation_without_driving_test(self):
        self.assertTrue(CHECKER.is_file(), "traceability checker is missing")
        checker = load_checker()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            feature = fixture(root)
            self.assertEqual(checker.check(root, feature, "partial"), [])
            invocation = subprocess.run(
                [sys.executable, str(CHECKER), "--root", str(root), "--feature-dir", str(feature),
                 "--mode", "partial"], capture_output=True, text=True,
            )
            self.assertEqual(invocation.returncode, 0, invocation.stderr + invocation.stdout)
            path = feature / "tasks.md"
            original = path.read_text()
            cases = {
                "missing driver": original.replace("Make pass: T001", "Make pass: T999", 1),
                "unchecked driver": original.replace("[X] T001", "[ ] T001", 1),
                "misordered IDs": original.replace("T002 Make pass", "T004 Make pass", 1),
                "missing AC": original.replace("| AC-ADM-001 / FR-001 |", "| FR-001 |"),
                "missing port row": original.replace("| Clock | T004 | T005 | T006 | T008 | T009 |", ""),
                "unknown FR": original.replace("(FR-001, AC-ADM-001)", "(FR-999, AC-ADM-001)", 1),
                "premature artifact": original.replace("[ ] T003", "[X] T003", 1),
                "unpaired port": original.replace("| Clock | T004 | T005 | T006 | T008 | T009 |",
                                                  "| Clock | T004 | T005 | | T008 | T009 |"),
            }
            for name, tasks in cases.items():
                with self.subTest(case=name):
                    path.write_text(tasks)
                    self.assertTrue(checker.check(root, feature, "partial"), name)
            path.write_text(original)
            (root / "scripts/behavior.py").unlink()
            self.assertTrue(checker.check(root, feature, "partial"), "missing completed artifact")
            put(root, "scripts/behavior.py", "def behavior(): return 1\n")
            self.assertEqual(checker.check(root, feature, "partial"), [])
            driver = root / "scripts/tests/driver.py"
            original_driver = driver.read_text()
            driver.write_text("# def test_driving_test(): pass\n")
            self.assertTrue(checker.check(root, feature, "partial"), "comments are not driving tests")
            driver.write_text(original_driver)
            self.assertTrue(checker.check(root, feature, "final"), "unfinished symbols cannot pass final")


IDENTITY = "specs/002-identity-session-lifecycle"


class IdentityTraceabilityTest(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.feature = self.root / IDENTITY
        self.checker = load_checker()
        for path in ("spec.md", "tasks.md", "contracts/ports.md", "contracts/lifecycle.md",
                     "evidence/baseline.md"):
            source = (ROOT / IDENTITY / path).read_text()
            if path == "tasks.md":
                source = source.replace("- [X] T", "- [ ] T")
            put(self.root, f"{IDENTITY}/{path}", source)
        self.ledger = self.feature / "tasks.md"
        self.planned = self.ledger.read_text()

    def checked_through(self, number):
        ledger = self.planned
        for task in range(1, number + 1):
            ledger = ledger.replace(f"- [ ] T{task:03} ", f"- [X] T{task:03} ")
        self.ledger.write_text(ledger)

    def test_partial_accepts_planning_inventory_and_rejects_missing_acceptance_case(self):
        self.assertEqual(self.checker.check(self.root, self.feature, "partial"), [])
        self.ledger.write_text(self.planned.replace("AC-IDN-1, AC-IDN-2, SC-01", "AC-IDN-2, SC-01"))
        self.assertIn("missing requirement coverage: AC-IDN-1",
                      self.checker.check(self.root, self.feature, "partial"))

    def test_partial_rejects_missing_contract_port(self):
        port_matrix = self.feature / "contracts/ports.md"
        port_matrix.write_text("\n".join(line for line in port_matrix.read_text().splitlines()
                                         if "`OtpRepository`" not in line))
        self.assertIn("missing port: OtpRepository", self.checker.check(self.root, self.feature, "partial"))

    def test_checked_port_requires_every_real_runner_execution(self):
        self.checked_through(19)
        errors = self.checker.check(self.root, self.feature, "partial")
        self.assertIn("identity_sms_sender_contract: missing executed real runner infra-sms/kavenegar", errors)
        self.assertIn("identity_sms_sender_contract: missing executed real runner infra-sms/sms-ir", errors)

    def test_checked_service_requires_mock_and_fake_execution(self):
        self.checked_through(25)
        errors = self.checker.check(self.root, self.feature, "partial")
        self.assertIn("T025: missing executed service mock driver T023", errors)
        self.assertIn("T025: missing executed service fake driver T024", errors)

    def test_checked_implementation_requires_its_earlier_drivers(self):
        self.checked_through(25)
        self.ledger.write_text(self.ledger.read_text().replace("[X] T024", "[ ] T024"))
        self.assertIn("T025: prerequisite T024 is incomplete",
                      self.checker.check(self.root, self.feature, "partial"))

    def test_source_and_discovery_are_not_executed_named_witnesses(self):
        self.checked_through(22)
        witness = "iranian_phone_forms_round_trip_to_one_key"
        put(self.root, "crates/identity/tests/otp_domain.rs",
            f"#[test] fn {witness}() {{ assert_eq!(1 + 1, 2); }}\n")
        header = "| Task | Witness | Mode | Revision | Command | Exit | Selected | Executed | Result | Observation |\n"
        for command in ("cargo nextest list -p identity", "cargo nextest run -p identity"):
            with self.subTest(command=command):
                put(self.root, f"{IDENTITY}/evidence/traceability.md", header +
                    f"| T020 | `{witness}` | unit | {'a' * 40} | `{command}` | 0 | 1 | 0 | discovery | Listed. |\n")
                self.assertIn(f"T020: missing executed witness {witness}",
                              self.checker.check(self.root, self.feature, "partial"))
        put(self.root, f"{IDENTITY}/evidence/traceability.md", header +
            f"| T020 | `{witness}` | unit | {'a' * 40} | `cargo nextest run -p identity --test otp_domain {witness}` | 0 | 1 | 1 | green | Passed. |\n")
        self.assertNotIn(f"T020: missing executed witness {witness}",
                         self.checker.check(self.root, self.feature, "partial"))

    def test_002_partial_precheck_and_final_signoff_have_distinct_markers(self):
        self.checked_through(85)
        self.assertNotIn("T086: final requires completed task", self.checker.check(self.root, self.feature, "partial"))
        self.assertIn("T086: final requires completed task", self.checker.check(self.root, self.feature, "final"))
        self.ledger.write_text(self.ledger.read_text().replace("[X] T085", "[ ] T085").replace("[ ] T086", "[X] T086"))
        self.assertIn("T086: prerequisite T085 is incomplete", self.checker.check(self.root, self.feature, "partial"))
        self.assertIn("T085: final requires completed task", self.checker.check(self.root, self.feature, "final"))
        self.checked_through(86)
        self.assertNotIn("T086: final requires completed task", self.checker.check(self.root, self.feature, "final"))


if __name__ == "__main__":
    unittest.main()
