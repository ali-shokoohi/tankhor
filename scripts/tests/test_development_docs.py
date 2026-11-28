"""T487: operator handoff must describe the delivered release and its limits."""
from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[2]
FEATURE = ROOT / 'specs/001-admin-foundation'


class DevelopmentDocsTest(unittest.TestCase):
    def test_operator_docs_cover_real_fake_seed_security_and_device_acceptance(self):
        guide = (ROOT / 'docs/development.md').read_text()
        quick = (FEATURE / 'quickstart.md').read_text()
        for command in ('--features dev-fakes', 'seed-foundation --system-id', '--operation-id',
                        'TANKHOR_MIGRATION_DATABASE_URL', 'TANKHOR_RESTORE_GATE',
                        'TANKHOR_TRUSTED_PROXY_IPS', 'TANKHOR_BOOTSTRAP_PHONE',
                        'TANKHOR_AUTH_ENCRYPTION_KEY', 'scripts/check-release-features.py'):
            self.assertIn(command, guide)
        self.assertNotRegex(quick, r'(?m)^cargo run .* -- seed-foundation$')
        for line in (FEATURE / 'data-model.md').read_text().split('## 2. Exact initial registry')[1].split('Flag keys')[0].splitlines():
            cells = [s.strip() for s in line.strip('|').split('|')]
            if len(cells) == 6 and '_' in cells[0]:
                self.assertIn(f'| {cells[0]} | {cells[1]} |', guide)
        for flag in ('partner_widget_api','percentage_rollout','per_user_usage_limits','ticketing','external_notifications','paid_share_billing'):
            self.assertIn(flag, guide)
        checklist = (FEATURE / 'checklists/acceptance.md').read_text()
        for field in ('iOS Safari', 'Android Chrome', 'VoiceOver', 'TalkBack', 'token freeze',
                      'Device / OS', 'Tester', 'Evidence', 'PENDING'):
            self.assertIn(field, checklist)
