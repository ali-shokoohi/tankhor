#!/usr/bin/env python3
"""Verify release/default feature closure excludes testkit, mocks, and fakes, and dev-fakes is debug-only."""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import subprocess
import sys

FORBIDDEN_FEATURES = ("mocks", "fakes", "dev-fakes")


def run_cargo(args: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["cargo", "--offline", *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        check=False,
    )


def check_identity_features(manifest_path: Path) -> list[str]:
    violations = []
    for mocks in (False, True):
        args = ["tree", "--locked", "--manifest-path", str(manifest_path), "-p", "identity",
                "-e", "normal,build", "--target", "all", "--prefix", "none", "-f", "{p}|{f}"]
        if mocks:
            args += ["--features", "identity/mocks"]
        tree = run_cargo(args, cwd=manifest_path.parent)
        mode = "explicit mocks" if mocks else "default/release"
        if tree.returncode:
            violations.append(f"identity {mode} graph does not resolve: {tree.stderr.strip()}")
            continue
        rows = re.findall(r"^(\S+) v[^|\n]+\|([^\s]*)", tree.stdout, re.M)
        packages = {name for name, _ in rows}
        enabled = {(name, feature) for name, features in rows for feature in features.split(",")}
        if mocks and (("identity", "mocks") not in enabled or "mockall" not in packages):
            violations.append("identity explicit mocks graph lacks mock support")
        if not mocks and (packages & {"mockall", "testkit"}
                          or any(feature in FORBIDDEN_FEATURES for _, feature in enabled)):
            violations.append("identity default/release graph includes test-only features or packages")
    return violations


def check_release_features(manifest_path: Path, *, require_identity: bool = False) -> list[str]:
    manifest_path = manifest_path.resolve()
    root = manifest_path.parent
    violations: list[str] = []

    # 1. Inspect default/release normal+build feature closure of `app` via `cargo tree`.
    default_tree = run_cargo(
        [
            "tree",
            "--manifest-path",
            str(manifest_path),
            "-p",
            "app",
            "-e",
            "normal,build",
            "-f",
            "{p} [{f}]",
        ],
        cwd=root,
    )
    if default_tree.returncode != 0:
        return [f"cargo tree failed on default graph: {default_tree.stderr.strip()}"]

    for line in default_tree.stdout.splitlines():
        if "testkit v" in line:
            violations.append(f"default/release app closure includes testkit: {line.strip()}")
        for feat in FORBIDDEN_FEATURES:
            if feat in line:
                violations.append(
                    f"default/release app closure enables forbidden feature `{feat}`: {line.strip()}"
                )

    # 2. Inspect explicit `app/dev-fakes` debug feature closure.
    fake_tree = run_cargo(
        [
            "tree",
            "--manifest-path",
            str(manifest_path),
            "-p",
            "app",
            "--features",
            "app/dev-fakes",
            "-e",
            "normal,build",
            "-f",
            "{p} [{f}]",
        ],
        cwd=root,
    )
    if fake_tree.returncode != 0:
        violations.append(f"cargo tree failed on app/dev-fakes graph: {fake_tree.stderr.strip()}")
    else:
        text = fake_tree.stdout
        if "dev-fakes" not in text or "testkit v" not in text or "fakes" not in text or "mocks" not in text:
            violations.append(
                "app/dev-fakes closure missing required explicit dev-fakes/testkit/fakes/mocks wiring"
            )

    # 3. Negative release-build invocation: `--release -p app --features dev-fakes` must fail!
    release_check = run_cargo(
        [
            "check",
            "--manifest-path",
            str(manifest_path),
            "--release",
            "-p",
            "app",
            "--features",
            "dev-fakes",
        ],
        cwd=root,
    )
    if release_check.returncode == 0:
        violations.append(
            "cargo check --release -p app --features dev-fakes unexpectedly succeeded"
        )
    elif "feature `dev-fakes` is debug-only and forbidden in release builds" not in release_check.stderr:
        violations.append("release dev-fakes check did not reach the intended compile-time refusal")

    if require_identity or (root / "crates/identity/Cargo.toml").is_file():
        violations.extend(check_identity_features(manifest_path))

    return violations


def main() -> int:
    parser = argparse.ArgumentParser(description="Tankhor release feature closure checker")
    parser.add_argument(
        "--manifest-path",
        type=Path,
        default=Path(__file__).resolve().parents[1] / "Cargo.toml",
        help="workspace Cargo.toml path",
    )
    parser.add_argument("--require-identity", action="store_true", help="require the identity workspace member")
    args = parser.parse_args()

    violations = check_release_features(args.manifest_path, require_identity=args.require_identity)
    if violations:
        for violation in violations:
            print(f"release feature violation: {violation}")
        return 1

    print("release feature check passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
