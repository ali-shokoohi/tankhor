import importlib.util
import json
from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[2]


class QualityGatesTest(unittest.TestCase):
    def test_quality_gates_enforce_decided_coverage_without_invented_thresholds(self):
        path = ROOT / 'scripts/check-quality-gates.py'
        self.assertTrue(path.is_file(), 'no executable quality policy for present crates')
        spec = importlib.util.spec_from_file_location('quality', path)
        gate = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(gate)
        for name in ('kernel', 'identity', 'wallet', 'generation'):
            self.assertFalse(gate.covered(name, 8999, 10000))
            self.assertTrue(gate.covered(name, 90, 100))
            self.assertFalse(gate.covered(name, 0, 0))
        self.assertTrue(gate.covered('admin', 4, 100))
        self.assertEqual(set(gate.MUTATION), {'wallet', 'generation'})
        self.assertFalse(gate.reviewed({'a', 'b'}, {'a': 'tracked in issue 12'}))
        self.assertFalse(gate.reviewed({'a'}, {'a': ' '}))
        self.assertTrue(gate.reviewed({'a'}, {'a': 'gap recorded: test overflow branch'}))
        for workflow,mode in [('ci','coverage'),('nightly','mutation')]:
            steps=json.loads((ROOT/f'.github/workflows/{workflow}.yml').read_text())['jobs']['checks']['steps']
            self.assertTrue(any(f'check-quality-gates.py {mode}' in s.get('run','') for s in steps))
