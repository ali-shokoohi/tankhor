"""Measure delivered crates; fail closed on missing, failed or insufficient evidence."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
REQUIRED = ('kernel', 'wallet', 'generation', 'identity')
MUTATION = ('wallet', 'generation')


def covered(name, hits, total):
    return (0 <= hits <= total and
            (name not in REQUIRED or (total > 0 and 100 * hits >= 90 * total)))


def reviewed(survivors, reviews):
    return all(isinstance(reviews.get(s), str) and reviews[s].strip() for s in survivors)


def workspace():
    raw = subprocess.check_output(['cargo', 'metadata', '--locked', '--no-deps',
                                   '--format-version', '1'], cwd=ROOT)
    meta = json.loads(raw)
    return {p['name']: Path(p['manifest_path']).resolve().parent for p in meta['packages']
            if p['id'] in meta['workspace_members']}


def coverage(packages, directory, required_only):
    passed = True
    for name, package in sorted(packages.items()):
        if required_only and name not in REQUIRED:
            continue
        report = directory / (name + '.json')
        subprocess.run(['cargo', 'llvm-cov', 'nextest', '--locked', '-p', name,
                        '--all-features', '--json', '--summary-only', '--output-path', str(report)],
                       check=True, cwd=ROOT)
        rows = [f['summary']['lines'] for unit in json.loads(report.read_text())['data']
                for f in unit['files'] if Path(f['filename']).resolve().is_relative_to(package / 'src')]
        if not rows:
            raise ValueError(f'{name}: no measured source files')
        hits, total = (sum(row[k] for row in rows) for k in ('covered', 'count'))
        ok = covered(name, hits, total)
        print(f'{name}: {hits}/{total} source lines; ' + ('report only' if name not in REQUIRED
              else 'PASS (>=90%)' if ok else 'FAIL (<90% or no lines)'), flush=True)
        passed &= ok
    return passed


def mutation(packages, directory):
    passed = True
    for name in MUTATION:
        if name not in packages:
            continue
        out = directory / name
        out.mkdir()
        pattern = (packages[name].relative_to(ROOT) / 'src/domain/**/*.rs').as_posix()
        result = subprocess.run(['cargo', 'mutants', '-p', name, '--file', pattern,
                                 '--output', str(out)], cwd=ROOT)
        # 2 denotes surviving mutants; all other non-successes need investigation.
        results = out / 'mutants.out'
        if result.returncode not in (0, 2):
            raise ValueError(f'{name}: mutation run failed ({result.returncode})')
        outcomes = json.loads((results / 'outcomes.json').read_text())
        if outcomes['total_mutants'] <= 0:
            raise ValueError(f'{name}: no domain mutants exercised')
        missed = set((results / 'missed.txt').read_text().splitlines())
        if len(missed) != outcomes['missed']:
            raise ValueError(f'{name}: incomplete survivor inventory')
        path = ROOT / 'specs/001-admin-foundation/evidence/mutation-reviews' / (name + '.json')
        reviews = json.loads(path.read_text()) if path.is_file() else {}
        for survivor in sorted(missed):
            print(f'{name}: {survivor}: {reviews.get(survivor, "UNREVIEWED")}')
        passed &= reviewed(missed, reviews)
        print(f'{name}: {len(missed)} surviving domain mutants')
    return passed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('mode', choices=('coverage', 'mutation'))
    parser.add_argument('--required-only', action='store_true', help='measure only crates with a coverage floor')
    args = parser.parse_args()
    packages = workspace()
    if 'kernel' not in packages:
        raise ValueError('required Foundation kernel is missing')
    for name in REQUIRED if args.mode == 'coverage' else MUTATION:
        if name not in packages:
            print(f'{name}: NOT DELIVERED; {args.mode} evidence outstanding', flush=True)
    with tempfile.TemporaryDirectory() as tmp:
        if args.mode == 'coverage':
            return coverage(packages, Path(tmp), args.required_only)
        return mutation(packages, Path(tmp))


if __name__ == '__main__':
    try:
        sys.exit(0 if main() else 1)
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        sys.exit(f'quality gate unavailable: {error}')
