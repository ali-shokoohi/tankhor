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
from collections import defaultdict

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
    if feature.name == '002-identity-session-lifecycle':
        return check_identity(root, feature, mode)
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


IDENTITY_REFERENCE = re.compile(r'\b(?:FR-IDN-\d{2}|AC-IDN-\d+|SC-\d{2})\b')
IDENTITY_PORTS = {
    'AccountRepository': ('account_repository_contract', 18, ('infra-postgres',)),
    'OtpRepository': ('otp_repository_contract', 18, ('infra-postgres',)),
    'SessionRepository': ('identity_session_repository_contract', 18, ('infra-postgres',)),
    'OriginRepository': ('origin_repository_contract', 18, ('infra-postgres',)),
    'RateLimiter': ('identity_rate_limiter_contract', 18, ('infra-postgres',)),
    'IdentityAuditRepository': ('identity_audit_repository_contract', 18, ('infra-postgres',)),
    'IdentityCrypto': ('identity_crypto_contract', 15, ('infra-auth',)),
    'SmsSender': ('identity_sms_sender_contract', 16, ('infra-sms/kavenegar', 'infra-sms/sms-ir')),
    'IdGenerator': ('id_generator_contract', 13, ('infra-system',)),
    'Clock': ('clock_contract', 19, ('infra-system',)),
    'UnitOfWork': ('unit_of_work_contract', 19, ('infra-postgres',)),
    'SettingsRepository': ('settings_repository_contract', 19, ('infra-postgres',)),
}
IDENTITY_SERVICES = {
    25: (23, 24), 29: (26, 27), 32: (30, 31), 43: (41, 42),
    51: (49, 50), 54: (52, 53), 58: (55, 56), 66: (64, 65),
    69: (67, 67, 68, 68), 72: (70, 71), 76: (73, 74),
}
IDENTITY_DRIVER_GREEN = dict(zip(
    (20, 21, 24, 27, 28, 33, 42, 44, 47, 50, 53, 56, 57, 59, 64, 68, 70, 71, 75, 77, 80),
    (22, 22, 25, 29, 29, 35, 43, 45, 48, 51, 54, 58, 58, 60, 66, 69, 72, 72, 76, 78, 82),
))
IDENTITY_EVIDENCE = '| Task | Witness | Mode | Revision | Command | Exit | Selected | Executed | Result | Observation |'


def identity_evidence(path):
    """Read recorded executions; a listing, compile error or setup failure earns no pass."""
    passed, errors = defaultdict(list), []
    if not path.is_file():
        return passed, errors
    for index, cells in enumerate(table(path.read_text(), IDENTITY_EVIDENCE), 1):
        if len(cells) != 10:
            errors.append(f'invalid execution evidence row {index}')
            continue
        task, name, mode, revision, command, status, selected, executed, result, observation = cells
        name, command = name.strip('`'), command.strip('`')
        valid = (re.fullmatch(r'T\d{3}', task) and mode and name and observation and command
                 and re.fullmatch(r'[0-9a-f]{40}(?:\+worktree)?', revision)
                 and all(re.fullmatch(r'[0-9]+', value) for value in (status, selected, executed)))
        if not valid:
            errors.append(f'invalid execution evidence row {index}')
            continue
        if result not in {'green', 'first-pass'}:
            continue
        if (status != '0' or not 0 < int(executed) <= int(selected)
                or re.search(r'\bnextest\s+list\b|--list\b|--no-run\b', command)):
            errors.append(f'{task}: invalid passing evidence for {name}')
            continue
        passed[(int(task[1:]), name, mode)].append(index)
    return passed, errors


def check_identity(root, feature, mode):
    text = (feature / 'tasks.md').read_text()
    records = [(int(number), state.lower() == 'x', desc) for state, number, desc in TASK.findall(text)]
    tasks = {number: checked for number, checked, _ in records}
    errors = []
    if list(tasks) != list(range(1, 87)) or len(records) != 86:
        errors.append('task IDs must be unique, contiguous and ordered (T001–T086)')
    first_open = next((number for number, checked, _ in records if not checked), 87)
    for number, checked, desc in records:
        if checked and first_open < number:
            errors.append(f'T{number:03}: prerequisite T{first_open:03} is incomplete')
        if not checked and mode == 'final':
            errors.append(f'T{number:03}: final requires completed task')
        if checked:
            for path in paths(desc):
                if not (root / path).exists():
                    errors.append(f'T{number:03}: missing required artifact {path}')

    required = set(IDENTITY_REFERENCE.findall((feature / 'spec.md').read_text()))
    covered = set()
    passed, evidence_errors = identity_evidence(feature / 'evidence/traceability.md')
    errors.extend(evidence_errors)
    passed_names = {(task, name) for task, name, _ in passed}
    # Some approved driver paths are in continuations rather than the checkbox line.
    task_region = text.split('## Serial dependencies and delivery order', 1)[0]
    matches = list(TASK.finditer(task_region))
    ends = [match.start() for match in matches[1:]] + [len(task_region)]
    task_descriptions = {
        int(match[2]): task_region[match.start():end]
        for match, end in zip(matches, ends)
    }
    for cells in table(text, '| Requirement / decision |'):
        if len(cells) != 5:
            errors.append('invalid identity requirement coverage row')
            continue
        label, driver, implementation, _, _ = cells
        references = set(IDENTITY_REFERENCE.findall(label))
        covered.update(references)
        driver_ids, implementation_ids = ids(driver), ids(implementation)
        if (not driver_ids or any(task not in tasks for task in driver_ids + implementation_ids)
                or (not implementation_ids and references != {'FR-IDN-09'})):
            errors.append(f'invalid requirement task links: {label}')
            continue
        if references == {'FR-IDN-09'} and (implementation_ids or not driver.startswith('OUT')):
            errors.append('FR-IDN-09 must remain out of scope')
        for item in driver.split(';'):
            named = re.findall(r'`(\w+)`', item)
            linked = ids(item)
            if named and not linked:
                # Adjacent names with one shared suffix, e.g. the two T044 guards.
                errors.append(f'missing driver task link: {item.strip()}')
            for task in linked:
                if not tasks.get(IDENTITY_DRIVER_GREEN.get(task, task)):
                    continue
                for name in named:
                    if (task, name) not in passed_names:
                        errors.append(f'T{task:03}: missing executed witness {name}')
                        continue
                    desc = task_descriptions[task]
                    sources = task_source(root, desc)
                    if not (re.search(rf'\b(?:fn|def)\s+(?:test_)?{name}\s*[(<]', sources)
                            or playwright_driver(root, desc, name)):
                        errors.append(f'T{task:03}: driving test symbol missing: {name}')
    errors.extend(f'missing requirement coverage: {reference}' for reference in sorted(required - covered))
    errors.extend(f'unknown requirement coverage: {reference}' for reference in sorted(covered - required))
    errors.extend(check_identity_ports(feature, tasks, passed))
    for implementation, drivers in IDENTITY_SERVICES.items():
        if tasks.get(implementation):
            for driver, kind in zip(drivers, ('mock', 'fake') * (len(drivers) // 2)):
                if not any(task == driver and variant == kind and name != 'suite' for task, name, variant in passed):
                    errors.append(f'T{implementation:03}: missing executed service {kind} driver T{driver:03}')

    if tasks.get(85) and not (feature / 'evidence/handoffs.md').is_file():
        errors.append('T085: missing downstream and external handoff evidence')
    if (tasks.get(86) or mode == 'final') and not (feature / 'evidence/checkpoint.md').is_file():
        errors.append('T086: missing checkpoint evidence')
    if first_open >= 86 and not errors:
        errors.extend(check_graphs(root))
    return errors


def check_identity_ports(feature, tasks, passed):
    contract = (feature / 'contracts/ports.md').read_text()
    inventory = defaultdict(list)
    for cells in table(contract, '| Trait and proposed operations |'):
        if len(cells) == 3:
            for port in re.findall(r'`(?:identity::)?([A-Z]\w+)`', cells[0]):
                inventory[port].append(cells[2])
    errors = [f'unknown port: {port}' for port in sorted(inventory.keys() - IDENTITY_PORTS.keys())]
    for port, (suite, gate, real_runners) in IDENTITY_PORTS.items():
        if not inventory[port]:
            errors.append(f'missing port: {port}')
        elif len(inventory[port]) != 1 or f'`{suite}`' not in inventory[port][0]:
            errors.append(f'{port}: invalid shared contract inventory')
        fake_task = 19 if gate == 19 else 11
        fake = passed[(fake_task, suite, 'fake')]
        if tasks.get(fake_task) and not fake:
            errors.append(f'{suite}: missing executed fake runner')
        if tasks.get(gate):
            # T019 also requires fresh verification of the unchanged shared ports.
            for runner in real_runners:
                real = passed[(17 if gate == 18 else gate, suite, runner)]
                if not real:
                    errors.append(f'{suite}: missing executed real runner {runner}')
                elif fake and min(real) <= min(fake):
                    errors.append(f'{suite}: fake GREEN must precede real runner {runner}')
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
