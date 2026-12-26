# Copyright (c) Meta Platforms, Inc. and affiliates.
#
# This source code is licensed under the MIT license found in the
# LICENSE file in the root directory of this source tree.

"""Smoke-test an installed pyrefly-web wheel.

Usage: python smoke_test.py <expected-version>

Run it with the interpreter the wheel is installed into, with that
environment's scripts directory on PATH. It exits 1 if any check fails.
"""

import importlib.metadata
import subprocess
import sys
import tempfile
from pathlib import Path

# The sources are string literals so that ruff, which targets Python 3.13
# here, never parses a t-string.
TDOM_STUB = """from string.templatelib import Template

def html(template: Template) -> str: ...
"""
MAIN = """from tdom import html

def Card(*, title: str) -> str:
    return title

print(html(t"<{Card} />"))
"""


def run(args: list[str], cwd: str | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(args, cwd=cwd, capture_output=True, text=True)


def check_versions(expected: str) -> str | None:
    try:
        installed = importlib.metadata.version("pyrefly-web")
        import pyrefly
    except (importlib.metadata.PackageNotFoundError, ImportError) as e:
        return repr(e)
    if installed != expected or pyrefly.__version__ != expected:
        return f"distribution {installed}, pyrefly.__version__ {pyrefly.__version__}"
    return None


def check_tdom_component() -> str | None:
    with tempfile.TemporaryDirectory() as tmp:
        Path(tmp, "tdom.pyi").write_text(TDOM_STUB)
        Path(tmp, "main.py").write_text(MAIN)
        # Without a config file, Pyrefly uses the `basic` preset, which does not
        # report missing arguments.
        result = run(
            [
                "pyrefly",
                "check",
                "--python-version",
                "3.14",
                "--preset",
                "default",
                "main.py",
            ],
            tmp,
        )
    output = result.stdout + result.stderr
    if (
        result.returncode != 1
        or output.count("missing-argument") != 1
        or "title" not in output
    ):
        return f"exit code {result.returncode}:\n{output}"
    return None


def check_cli(args: list[str]) -> str | None:
    """Run a command and report its whole output when it fails."""
    result = run(args)
    if result.returncode:
        return f"exit code {result.returncode}:\n{result.stdout}{result.stderr}"
    return None


def main() -> int:
    expected = sys.argv[1]
    checks = {
        "pyrefly --version": lambda: check_cli(["pyrefly", "--version"]),
        "python -m pyrefly --version": lambda: check_cli(
            [sys.executable, "-m", "pyrefly", "--version"]
        ),
        "versions": lambda: check_versions(expected),
        "tdom component error": check_tdom_component,
    }
    failed = False
    for name, check in checks.items():
        problem = check()
        if problem is None:
            print(f"ok: {name}")
        else:
            print(f"FAIL: {name}: {problem}")
            failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
