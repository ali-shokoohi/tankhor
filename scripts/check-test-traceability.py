#!/usr/bin/env python3
"""Task/requirement traceability and source-backed port evidence (T031).

Partial mode checks planned links and completed artifacts only. Final mode additionally
requires declared port implementations, generic-suite invocations, positive direct mock
interactions and resolved application real/fake feature graphs. This structural gate does
not replace compiling/running the suites or establish observed red/green history.
"""

import argparse
from pathlib import Path
import re
import subprocess
import json
import tomllib

TASK = re.compile(r"^- \[([ Xx])\] T(\d{3}) (.+)$", re.MULTILINE)
TASK_ID = re.compile(r"T(\d{3})(?:[–-]T?(\d{3}))?")
REFERENCE = re.compile(r"\b(?:AC-ADM-\d{3}|FR-\d{3})\b")
PATH = re.compile(r"`((?:crates|scripts|docs|deploy|e2e|\.github|\.config|\.cargo)/[^`]+|Cargo\.(?:toml|lock)|rust-toolchain\.toml|deny\.toml|justfile)`")


def ids(text):
    result = []
    for match in TASK_ID.finditer(text):
        first = int(match[1])
        last = int(match[2]) if match[2] else first
        result.extend(range(first, last + 1))
    return result


def paths(text):
    return [match[1] for match in PATH.finditer(text)
            if not any(char in match[1] for char in (" ", "*", "{", ","))]


def table(text, heading):
    rows = []
    enabled = False
    for line in text.splitlines():
        if line.startswith(heading):
            enabled = True
            continue
        if enabled:
            if not line.startswith("|"):
                break
            cells = [cell.strip() for cell in line.strip("|").split("|")]
            if not all(re.fullmatch(r"[- :]+", cell) for cell in cells):
                rows.append(cells)
    return rows


def uncomment(source):
    # Preserve strings while removing Rust/Python comments; comment-only symbols cannot
    # satisfy evidence. Token scanning keeps braces in quoted literals out of body parsing.
    token = re.compile(r'"(?:\\.|[^"\\])*"|\'[^\'\n]*\'|//[^\n]*|/\*.*?\*/|(?m:^\s*#[^\[\n][^\n]*)', re.DOTALL)
    return token.sub(lambda match: "" if match[0].startswith(("//", "/*", "#")) else match[0], source)


def task_source(root, description):
    return "\n".join(uncomment((root / path).read_text()) for path in paths(description)
                     if (root / path).is_file() and path.endswith((".rs", ".py")))


def playwright_driver(root, description, name):
    # Tokenize strings/comments first: text in a disabled registration, comment or
    # template literal is not an active test. Preserve the title token verbatim.
    token = re.compile(r'''//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\w+|[^\s]''', re.S)
    for path in paths(description):
        if path.endswith('.spec.ts') and (root / path).is_file():
            tokens = [t for t in token.findall((root / path).read_text()) if not t.startswith(('//', '/*'))]
            for i, title in enumerate(tokens):
                if title in (f'"{name}"', f"'{name}'") and tokens[max(0, i-2):i] == ['test', '('] and tokens[i+1:i+2] == [',']:
                    return True
    return False


def code(source):
    return re.sub(r'"(?:\\.|[^"\\])*"', '""', uncomment(source), flags=re.S)


def blocks(pattern, source, opening='{', closing='}'):
    """Match a declaration/call including its opening delimiter, then balance its body."""
    for match in re.finditer(pattern, source):
        depth = 1
        for token in re.finditer(f'[{re.escape(opening + closing)}]', source[match.end():]):
            depth += 1 if token[0] == opening else -1
            if not depth:
                end = match.end() + token.start()
                yield match, source[match.end():end], source[end+1:]
                break


FN = r'\bfn\s+(\w+)\b[^;{]*\{'
TEST = r'#\[(?:\w+::)?test(?:\([^\]]*\))?\]\s*(?:#\[(?!ignore)[^\]]*\]\s*)*(?:async\s+)?' + FN


def check(root, feature, mode):
    root, feature = Path(root), Path(feature)
    text = (feature / "tasks.md").read_text()
    records = [(int(number), state.lower() == "x", description)
               for state, number, description in TASK.findall(text)]
    errors = []
    expected_count = 491 if mode == 'final' else len(records)
    if [number for number, _, _ in records] != list(range(1, expected_count + 1)):
        errors.append("task IDs must be unique, contiguous and ordered")
    tasks = {number: (done, description) for number, done, description in records}
    specification = (feature / "spec.md").read_text()
    requirements = set(REFERENCE.findall(specification))
    for number, done, description in records:
        for reference in REFERENCE.findall(description):
            if reference not in requirements:
                errors.append(f"T{number:03}: unknown requirement {reference}")
        implementation = re.search(r"Make pass:\s*((?:T\d{3}(?:[–-]T?\d{3})?\s*)+)", description)
        if "Make pass:" in description and not implementation:
            errors.append(f"T{number:03}: missing preceding driving test")
        if implementation:
            for driver in ids(implementation[1]):
                record = tasks.get(driver)
                if not record or driver >= number or "Write failing test:" not in record[1]:
                    errors.append(f"T{number:03}: invalid preceding driver T{driver:03}")
                elif done and not record[0]:
                    errors.append(f"T{number:03}: driver T{driver:03} is incomplete")
        if done or mode == "final":
            for path in paths(description):
                if not (root / path).exists():
                    errors.append(f"T{number:03}: missing required artifact {path}")
            if "Write failing test:" in description:
                source = task_source(root, description)
                named = [name for name in re.findall(r"`(\w+)`", description)
                         if not name.startswith(("FR", "AC"))]
                for name in named:
                    if not re.search(rf"\b(?:fn|def)\s+(?:test_)?{name}\s*[(<]", source) and not playwright_driver(root, description, name):
                        errors.append(f"T{number:03}: driving test symbol missing: {name}")
        if mode == "final" and number != 491 and not done:
            errors.append(f"T{number:03}: final requires completed task")

    coverage = table(text, "| AC/FR ID |")
    covered = set()
    for cells in coverage:
        if len(cells) < 3:
            errors.append("invalid AC/FR coverage row")
            continue
        covered.update(REFERENCE.findall(cells[0]))
        for column in cells[1:3]:
            links = ids(column)
            if not links or any(link not in tasks for link in links):
                errors.append(f"invalid requirement task links: {cells[0]}")
    for reference in requirements - covered:
        # Contract/UX references are separate namespaces; local FRs and every local AC
        # must appear in the planned traceability table, not just task prose.
        errors.append(f"missing requirement coverage: {reference}")

    ports = table(text, "| Port | Trait task |")
    contract_text = (feature / "contracts/application-ports.md").read_text()
    expected_ports = set()
    for heading in ("| Port | Minimum operations |", "| Port | Production implementation |"):
        expected_ports.update(cells[0] for cells in table(contract_text, heading))
    actual_ports = [cells[0].split(" / ")[0] for cells in ports]
    if set(actual_ports) != expected_ports or len(actual_ports) != len(set(actual_ports)):
        errors.append("port inventory must match every contract port exactly once")
    for cells in ports:
        if len(cells) != 6:
            errors.append("invalid port completeness row")
            continue
        links = [ids(cell) for cell in cells[1:]]
        if any(not group or any(number not in tasks for number in group) for group in links):
            errors.append(f"{cells[0]}: missing planned port task")
            continue
        trait, contract, fake, real, mocks = links
        if not min(trait) < min(contract) < min(fake) < min(real):
            errors.append(f"{cells[0]}: fake contract must precede real adapter")
        if mode == "final":
            errors.extend(check_port(root, cells[0].split(" / ")[0], links, tasks))
    if mode == "final":
        errors.extend(check_graphs(root))
    return errors


def runner_witness(source, suites, contract, port, implementation):
    """Follow the argument in a registered test to a concrete adapter or typed harness."""
    source = code(source)
    associated = re.findall(rf'\btype\s+(\w+)\s*:\s*{port}\b', contract)
    types = {implementation}
    for declaration, body, _ in blocks(r'\bimpl\s+(\w+)\s+for\s+(\w+)\s*\{', source):
        if re.search(rf'\btrait\s+{declaration[1]}\b', contract) and any(
            re.search(rf'\btype\s+{slot}\s*=\s*{implementation}\s*;', body) for slot in associated
        ):
            types.add(declaration[2])
    for test, body, _ in blocks(TEST, source):
        for suite in suites:
            for call, args, tail in blocks(rf'\b{suite}(?:::<[^;]+?>)?\s*\(', body, '(', ')'):
                if not re.match(r'\s*\.await\b', tail):
                    continue
                for arg in re.finditer(r'(?:^|,)\s*&?\s*(\w+)', args):
                    target = arg[1]
                    if target in types:
                        return test[1], suite
                    assignments = re.findall(rf'\blet\s+(?:mut\s+)?{target}\s*=\s*(\w+)', body[:call.start()])
                    if assignments and assignments[-1] in types:
                        return test[1], suite
                    if assignments and any(re.search(rf'\bfn\s+{assignments[-1]}\s*\([^)]*\)\s*->\s*{ty}\s*\{{', source) for ty in types):
                        return test[1], suite


def service_uses(source, service, entry, field, port, operation):
    if not re.search(rf'\bstruct\s+{service}\b[^{{;]*\{{[^}}]*\b{field}\s*:\s*&(?:\s*\'\w+)?\s*(?:dyn\s+)?{port}\b', source):
        return False
    methods = {m[1]: body for _, impl, _ in blocks(rf'\bimpl\s+{service}\b[^{{;]*\{{', source)
               for m, body, _ in blocks(FN, impl)}
    pending, seen = [entry], set()
    while pending:
        name = pending.pop()
        if name in seen:
            continue
        seen.add(name)
        body = methods.get(name, '')
        if re.search(rf'\bself\s*\.\s*{field}\s*\.\s*{operation}\s*\(', body):
            return True
        pending.extend(re.findall(r'\bself\s*\.\s*(\w+)\s*\(', body))
    return False


def positive_count(chain, prefix):
    if re.search(r'\.(?:once\(\)|times\(\s*[1-9]\d*\s*\))', chain):
        return True
    # The bounded authorization matrix runs an explicitly positive case as well as a denial.
    condition = re.search(r'\.times\(usize::from\((\w+)\)\)', chain)
    return condition and re.search(rf'\bfor\s+{condition[1]}\s+in\s+\[\s*(?:false\s*,\s*)?true\b[^\]]*\]\s*\{{', prefix)


def mock_witness(mock, trait, applications, port):
    methods = set(re.findall(r'\bfn\s+(\w+)\s*\(', trait))
    for test, body, _ in blocks(TEST, code(mock)):
        for var in re.finditer(rf'\blet\s+(?:mut\s+)?(\w+)\s*=\s*Mock{port}::(?:new|default)\(', body):
            variable = var[1]
            scope = re.split(rf'\blet\s+(?:mut\s+)?{variable}\b', body[var.end():], maxsplit=1)[0]
            for exp in re.finditer(rf'\b{variable}\s*\.expect_(\w+)\(\)([^;]*)', scope):
                operation = exp[1]
                if operation not in methods or not positive_count(exp[2], body[:var.start()]):
                    continue
                after = scope[exp.start():]
                # Free application function with a typed parameter and a matching receiver.
                for call in re.finditer(rf'\b(\w+)\(\s*&(?:mut\s+)?{variable}\s*\)\s*\.await', after):
                    pat = rf'\bfn\s+{call[1]}\s*\(\s*(\w+)\s*:\s*&(?:impl|dyn)\s+{port}\s*\)[^;{{]*\{{'
                    for decl, impl, _ in blocks(pat, applications):
                        if re.search(rf'\b{decl[1]}\s*\.\s*{operation}\s*\(', impl):
                            return test[1], call[1], operation
                # Struct-literal injection followed by an awaited application method.
                for value, fields, tail in blocks(r'\b([A-Z]\w*)\s*\{', after):
                    field = re.search(rf'\b(\w+)\s*:\s*&{variable}\s*(?:,|$)', fields)
                    if not field:
                        continue
                    receiver = r'^'
                    binding = re.search(r'\blet\s+(\w+)\s*=\s*$', after[:value.start()])
                    if binding and re.match(r'\s*;', tail):
                        receiver = rf'\b{binding[1]}'
                        tail = re.split(rf'\blet\s+(?:mut\s+)?{binding[1]}\b', tail, maxsplit=1)[0]
                    for method, _, rest in blocks(receiver + r'\s*\.\s*(\w+)\s*\(', tail, '(', ')'):
                        if re.match(r'\s*\.await', rest) and service_uses(applications, value[1], method[1], field[1], port, operation):
                            return test[1], f'{value[1]}::{method[1]}', operation


def check_port(root, port, links, tasks):
    trait_ids, contract_ids, fake_ids, real_ids, mock_ids = links
    sources = ["\n".join(task_source(root, tasks[number][1]) for number in group) for group in links]
    trait, contract, fake, real, mock = sources
    errors = []
    if not re.search(rf"pub\s+trait\s+{port}\b", trait):
        errors.append(f"{port}: actual trait missing")
    if not re.search(r'cfg_attr\(any\(test,\s*feature\s*=\s*"mocks"\),\s*mockall::automock\)', trait) or (
        trait.find("mockall::automock") > trait.find("async_trait::async_trait")
    ) or "async_trait::async_trait" not in trait:
        errors.append(f"{port}: missing/misordered automock and async_trait")
    names = {name for number in contract_ids for name in re.findall(r'`(\w+_contract)`', tasks[number][1])}
    suites = [m[1] for m, _, _ in blocks(FN, code(contract)) if m[1].endswith('_contract') and (not names or m[1] in names)]
    if not suites or not re.search(rf"\b(?:\w+\s*:\s*|impl\s+){port}\b", contract):
        errors.append(f"{port}: generic shared contract missing")

    def implementations(source):
        return re.findall(rf"\bimpl(?:\s*<[^{{]+?>)?\s+{port}\s+for\s+(\w+)", source)

    fakes = set(implementations(fake))
    adapters = set(implementations(real))
    if not fakes:
        errors.append(f"{port}: actual fake implementation missing")
    if len(adapters) < (2 if port == "SmsSender" else 1):
        errors.append(f"{port}: actual real adapter(s) missing")
    # Only real Rust test-function bodies count, not filenames, prose or comments.
    for kind, types, pattern in (("fake", fakes, 'testkit/tests/**/*.rs'), ("real", adapters, 'infra-*/**/*.rs')):
        for implementation in types:
            if not any(runner_witness(src, suites, contract, port, implementation)
                       for path in (root / 'crates').glob(pattern) if implementation in (src := path.read_text())):
                errors.append(f"{port}: {implementation} lacks shared {kind} runner")
    applications = '\n'.join(code(path.read_text()) for path in (root / 'crates').glob('*/src/application/**/*.rs'))
    if not mock_witness(mock, trait, applications, port):
        errors.append(f"{port}: direct positive service mock interaction missing")
    return errors


def check_graphs(root):
    errors = []
    contexts = {tomllib.loads(manifest.read_text())['package']['name']
                for manifest in (root / 'crates').glob('*/Cargo.toml')
                if any((manifest.parent / 'src/ports').glob('*.rs'))}
    for fake in (False, True):
        command = ['cargo', 'tree', '--offline', '--manifest-path', str(root / 'Cargo.toml'),
                   '-p', 'app', '-e', 'normal,build', '--target', 'all', '--prefix', 'none', '-f', '{p}|{f}']
        if fake:
            command += ["--features", "app/dev-fakes"]
        result = subprocess.run(command, capture_output=True, text=True, check=False)
        if result.returncode:
            errors.append(f"{'fake' if fake else 'real'} feature graph does not resolve")
            continue
        # cargo metadata unifies features across unrelated workspace/dev units. Ask Cargo
        # for the selected app build itself, preserving normal and build edges on all targets.
        rows = re.findall(r'^(\S+) v[^|\n]+\|([^\s]*)', result.stdout, re.M)
        packages = {pkg for pkg, _ in rows}
        if 'app' not in packages:
            errors.append("feature graph requires the actual app composition root")
            continue
        test_features = {(pkg, f) for pkg, features in rows for f in features.split(',')
                         if f in {'mocks', 'fakes', 'dev-fakes'}}
        if not fake and (test_features or 'testkit' in packages):
            errors.append("real feature graph includes testkit/mocks/fakes")
        required = {('app', 'dev-fakes'), ('testkit', 'fakes')} | {(pkg, 'mocks') for pkg in contexts}
        if fake and (not contexts or not required <= test_features):
            errors.append("fake feature graph lacks explicit app/testkit/context test features")
    return errors


def main():
    parser = argparse.ArgumentParser(description="Task and source-backed port traceability")
    parser.add_argument("--mode", choices=("partial", "final"), default="partial")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--feature-dir", type=Path)
    arguments = parser.parse_args()
    root = arguments.root.resolve()
    feature = arguments.feature_dir
    if feature is None:
        active = json.loads((root / ".specify/feature.json").read_text())
        feature = root / active["feature_directory"]
    errors = check(root, feature, arguments.mode)
    for error in errors:
        print("traceability violation: " + error)
    if errors:
        return 1
    print(f"traceability {arguments.mode}: passed (structural evidence; test execution remains required)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
