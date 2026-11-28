"""Foundation release inventory. Never promote a Foundation run to product evidence."""
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
FEATURE = ROOT / 'specs/001-admin-foundation'


def report():
    plan = (FEATURE / 'contracts/test-plan.md').read_text().split('## 3. Guardrail ownership')[1].split('## 4.')[0]
    guards = re.findall(r'^\| (GR\d+) \| (GR\d+_\w+) \| ([0-9/]+) \|$', plan, re.M)
    prd = (ROOT / 'docs/tankhor-prd.md').read_text()
    journeys = re.findall(r'^### (J\d+) — (.+)$', prd, re.M)
    checklist = re.findall(r'^- \[([ xX])\] (.+)$', prd.split('## 16. Launch readiness')[1].split('## 17.')[0], re.M)
    if ([g for g, _, _ in guards] != [f'GR{i}' for i in range(1, 10)] or
            [j for j, _ in journeys] != [f'J{i}' for i in range(1, 6)] or not checklist):
        raise ValueError('invalid release inventory; owner review required')
    # Feature 001 supplies no owning-feature guardrail runs or complete product
    # journeys. Future owners must integrate actual runners, not checked boxes.
    return {'foundation': 'Separate checkpoint T491; J5 foundation covers only its foundation steps',
            'full_product': 'BLOCKED',
            'guardrails': {name: {'owners': owner.split('/'), 'status': 'BLOCKED'}
                           for _, name, owner in guards},
            'journeys': {key: {'title': title, 'status': 'BLOCKED'} for key, title in journeys},
            'launch_checklist': [item for mark, item in checklist if mark == ' '],
            'restore': {key: 'BLOCKED' for key in ('independent_worm_test_x','approval_replay_after_registry_rollback',
                        'maintenance_session_isolation','restored_session_and_factor_denial','live_worker_fencing',
                        'independent_roster_reconciliation','controlled_reopening','restore_integration_verification')}}


if __name__ == '__main__':
    result = report()
    print(json.dumps(result, indent=2, ensure_ascii=False))
    raise SystemExit(1 if result['full_product'] == 'BLOCKED' else 0)
