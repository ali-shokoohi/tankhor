"""T030: source-backed port/contract/mock inventory and real/fake feature graphs."""

from pathlib import Path
import tempfile
import unittest

from traceability_fixture import PORTS, fixture
from test_traceability import CHECKER, load_checker


class PortInventoryTest(unittest.TestCase):
    def test_factory_runner_requires_return_type_and_registered_suite_call(self):
        checker = load_checker()
        source = ('impl ClockHarness for H { type Target = FakeClock; }\n'
                  'async fn setup() -> H { H }\n'
                  '#[tokio::test] async fn run() { let h = setup().await; clock_contract(&h).await; }')
        contract = 'trait ClockHarness { type Target: Clock; }'
        for variant, expected in [(source, True), (source.replace('-> H', '-> Other'), False),
                                  (source.replace('= setup()', '= other()'), False)]:
            self.assertEqual(bool(checker.runner_witness(variant, ['clock_contract'], contract, 'Clock', 'FakeClock')), expected)

    def test_positive_loop_case_and_bound_service(self):
        checker = load_checker()
        mock = ('#[tokio::test] async fn run() { for allowed in [true, false] { let mut m = MockClock::new(); '
                'm.expect_act().times(usize::from(allowed)).returning(|| ()); '
                'let service = Read { port: &m }; service.execute().await; } }')
        application = "struct Read<'a> { port: &'a dyn Clock } impl Read<'_> { fn execute(&self) { self.port.act().await; } }"
        for variant, expected in [(mock, True), (mock.replace('true, false', 'false'), False),
                                  (mock.replace('service.execute', 'other.execute'), False)]:
            self.assertEqual(bool(checker.mock_witness(variant, 'fn act()', application, 'Clock')), expected)

    def test_bound_runner_and_service_evidence(self):
        checker = load_checker()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fixture(root, complete=True)
            paths = ['crates/context/src/ports/clock.rs', 'crates/testkit/src/contracts/clock.rs',
                     'crates/testkit/src/fakes/clock.rs', 'crates/infra-system/src/clock.rs',
                     'crates/testkit/tests/mock_clock.rs']
            tasks = {i: (True, f'`{p}`') for i, p in enumerate(paths)}
            def errors():
                return checker.check_port(root, 'Clock', [[i] for i in tasks], tasks)
            suite = root / paths[1]
            suite.write_text('pub trait ClockHarness { type Target: Clock; }\n'
                             'pub async fn clock_contract<H: ClockHarness>(h: &H) { h.target().act().await; }')
            runner = root / 'crates/testkit/tests/clock_fake.rs'
            valid_runner = ('impl ClockHarness for Harness { type Target = FakeClock; }\n'
                            '#[tokio::test] async fn fake_contract() { let h = Harness::new(); clock_contract(&h).await; }')
            runner.write_text(valid_runner)
            service = root / 'crates/context/src/application/clock.rs'
            valid_service = ('pub struct ReadClock<\'a> { pub clock: &\'a dyn Clock }\n'
                             'impl ReadClock<\'_> { async fn run(&self) { self.read().await; }\n'
                             'async fn read(&self) { self.clock.act().await; } }')
            service.write_text(valid_service)
            mock = root / paths[4]
            valid_mock = ('#[tokio::test] async fn service_calls_port() { let mut m = MockClock::new();\n'
                          'm\n.expect_act().once().returning(|| ()); ReadClock { clock: &m }.run().await; }')
            mock.write_text(valid_mock)
            for path, original, replacements, expected in [
                (runner, valid_runner, [('(&h)', '(&other)'), ('= FakeClock;', '= DifferentClock;'),
                 ('#[tokio::test]', ''), ('clock_contract(&h)', 'different_contract(&h)')],
                 'Clock: FakeClock lacks shared fake runner'),
                (mock, valid_mock, [('.once()', '.never()'), ('clock: &m', 'clock: &other'),
                 ('}.run()', '}.unrelated()'), ('#[tokio::test]', '')],
                 'Clock: direct positive service mock interaction missing'),
                (service, valid_service, [('self.read()', 'other.read()'), ('self.clock.act()', 'other.act()')],
                 'Clock: direct positive service mock interaction missing')]:
                for old, new in replacements:
                    with self.subTest(old=old):
                        path.write_text(original.replace(old, new))
                        self.assertIn(expected, errors())
                path.write_text(original)
            self.assertEqual(errors(), [])

    def test_app_features_are_not_unified_with_dev_dependencies(self):
        checker = load_checker()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fixture(root, complete=True)
            manifest = root / 'crates/app/Cargo.toml'
            original = manifest.read_text() + '\n[dev-dependencies]\ncontext={path="../context",features=["mocks"]}\n'
            manifest.write_text(original)
            self.assertEqual(checker.check_graphs(root), [])
            manifest.write_text(original.replace('context={path="../context"}', 'context={path="../context",features=["mocks"]}'))
            self.assertIn('real feature graph includes testkit/mocks/fakes', checker.check_graphs(root))

    def test_each_port_owning_context_needs_mocks_on_dev_graph(self):
        checker = load_checker()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fixture(root, complete=True)
            manifest = root / 'crates/app/Cargo.toml'
            text = manifest.read_text().replace('[dependencies]', '[dependencies]\nkernel={path="../kernel"}')
            workspace = root / 'Cargo.toml'
            workspace.write_text(workspace.read_text().replace('"crates/app"', '"crates/kernel","crates/app"'))
            kernel = root / 'crates/kernel'
            (kernel / 'src/ports').mkdir(parents=True)
            (kernel / 'src/lib.rs').write_text('pub mod ports { pub mod marker; }')
            (kernel / 'src/ports/marker.rs').write_text('pub trait Marker {}')
            (kernel / 'Cargo.toml').write_text((root / 'crates/context/Cargo.toml').read_text().replace('name="context"', 'name="kernel"'))
            manifest.write_text(text)
            self.assertIn('fake feature graph lacks explicit app/testkit/context test features', checker.check_graphs(root))
            manifest.write_text(text.replace('"context/mocks"', '"context/mocks","kernel/mocks"'))
            self.assertEqual(checker.check_graphs(root), [])

    def test_every_port_has_fake_real_contract_and_service_mock_evidence(self):
        self.assertTrue(CHECKER.is_file(), "actual-symbol inventory checker is missing")
        checker = load_checker()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            feature = fixture(root, complete=True)
            self.assertEqual(checker.check(root, feature, "final"), [])
            for port in PORTS:
                snake = port.lower()
                paths = [f"crates/context/src/ports/{snake}.rs",
                         f"crates/testkit/src/contracts/{snake}.rs",
                         f"crates/testkit/src/fakes/{snake}.rs",
                         f"crates/testkit/tests/{snake}_fake.rs",
                         f"crates/infra-system/src/{snake}.rs",
                         f"crates/infra-system/tests/{snake}.rs",
                         f"crates/testkit/tests/mock_{snake}.rs"]
                for relative in paths:
                    with self.subTest(port=port, missing=relative):
                        path = root / relative
                        original = path.read_text()
                        path.write_text("// filename and labels are not implementation evidence\n")
                        self.assertTrue(checker.check(root, feature, "final"), relative)
                        path.write_text(original)
            for port in ("IdGenerator", "AuditRepository"):
                path = root / f"crates/testkit/tests/mock_{port.lower()}.rs"
                original = path.read_text()
                for replacement in (original.replace("times(1)", "times(0)"),
                                    original.replace("expect_act()", "expect_unrelated_query()"),
                                    original.replace("service(&port).await;", "// service(&port).await;")):
                    path.write_text(replacement)
                    self.assertTrue(checker.check(root, feature, "final"), "zero-call/query-only evidence")
                path.write_text(original)
                service = root / f"crates/context/src/application/{port.lower()}.rs"
                original_service = service.read_text()
                service.write_text(f'pub async fn service(port: &impl {port}) {{ list_settings().await; }}\n')
                self.assertTrue(checker.check(root, feature, "final"),
                                "read-only query cannot stand in for ID generation or audit append")
                service.write_text(original_service)
            sms = root / "crates/infra-system/tests/smssender.rs"
            original = sms.read_text()
            sms.write_text(original.splitlines()[0])
            self.assertTrue(checker.check(root, feature, "final"), "both SMS adapters need runners")
            sms.write_text(original)
            manifest = root / "crates/app/Cargo.toml"
            original = manifest.read_text()
            manifest.write_text(original.replace("default=[]", 'default=["dev-fakes"]'))
            self.assertTrue(checker.check(root, feature, "final"), "real graph cannot include fakes")
            manifest.write_text(original.replace('"testkit/fakes"', '"testkit/missing"'))
            self.assertTrue(checker.check(root, feature, "final"), "fake graph must resolve with fakes")
            manifest.write_text(original)
            self.assertEqual(checker.check(root, feature, "final"), [])


if __name__ == "__main__":
    unittest.main()
