import json
from pathlib import Path
import re
import subprocess
import sys
import unittest


ROOT = Path(__file__).resolve().parents[2]


class ReleaseReadinessTest(unittest.TestCase):
    def test_full_product_release_blocks_missing_GR1_to_GR9_and_J1_to_J5(self):
        script = ROOT / 'scripts/check-release-readiness.py'
        self.assertTrue(script.is_file(), 'missing fail-closed full-product release gate')
        result = subprocess.run([sys.executable, script], cwd=ROOT, capture_output=True, text=True)
        self.assertEqual(result.returncode, 1, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report['full_product'], 'BLOCKED')
        contract = (ROOT / 'specs/001-admin-foundation/contracts/test-plan.md').read_text()
        guards = re.findall(r'^\| GR\d \| (GR\d_\w+) \| ([\d/]+) \|$', contract, re.M)
        self.assertEqual(len(guards), 9)
        for test, owner in guards:
            self.assertEqual(report['guardrails'][test], {'owners':owner.split('/'), 'status':'BLOCKED'})
        self.assertEqual(set(report['journeys']), {f'J{i}' for i in range(1, 6)})
        self.assertTrue(all(j['status'] == 'BLOCKED' for j in report['journeys'].values()))
        remaining = str(report['launch_checklist']).lower()
        for term in ('legal sign-off','accounting sign-off','trademark','logo','motion assets','restore drill'):
            self.assertIn(term, remaining)
        self.assertEqual(report['restore']['independent_worm_test_x'], 'BLOCKED')
        workflow = (ROOT / '.github/workflows/release-readiness.yml').read_text()
        for term in ('schedule','workflow_dispatch','check-release-readiness.py','run-backend.py','fake','real'):
            self.assertIn(term, workflow)
