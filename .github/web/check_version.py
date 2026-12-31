# Copyright (c) Meta Platforms, Inc. and affiliates.
#
# This source code is licensed under the MIT license found in the
# LICENSE file in the root directory of this source tree.

"""Check that the fork's two versions agree before a release is built.

The Cargo version in `pyrefly/Cargo.toml` is the upstream base version, and the
Python distribution version in `pyrefly/pyproject.toml` adds a `+web.N` label.
`FORK_BUILD_LABEL` in `crates/pyrefly_util/src/version.rs` is what
`pyrefly --version` appends. This checks that all three carry the same base
version and the same `web.N` label.
"""

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

from version_helpers import to_pypi  # noqa: E402

# `[0-9]` rather than `\d`: Python's `\d` also matches digits from other scripts,
# which packaging rejects.
LOCAL_LABEL = re.compile(r"^web\.[0-9]+$")


def problem(cargo: str, pyproject: str, rust_label: str) -> str | None:
    """Why the three versions do not agree, or `None` when they do."""
    py_base, plus, py_label = pyproject.partition("+")
    if not plus:
        return f"{pyproject} has no `+web.N` label"
    if not LOCAL_LABEL.fullmatch(py_label):
        return f"{pyproject} has the label `{py_label}`, not `web.N`"
    expected_rust_label = f"+{py_label}"
    if rust_label != expected_rust_label:
        return f"Rust FORK_BUILD_LABEL `{rust_label}` does not match `+{py_label}`"
    try:
        same = to_pypi(cargo) == to_pypi(py_base)
    except ValueError as error:
        return str(error)
    if not same:
        return f"{pyproject} does not match the Cargo version {cargo}"
    return None


def read_version(path: Path, *keys: str) -> str:
    table = tomllib.loads(path.read_text())
    for key in keys:
        table = table[key]
    return table


def read_rust_label(path: Path) -> str:
    match = re.search(
        r'^pub const FORK_BUILD_LABEL: &str = "([^"]+)"',
        path.read_text(),
        flags=re.MULTILINE,
    )
    if not match:
        raise ValueError("FORK_BUILD_LABEL not found in version.rs")
    return match.group(1)


def main() -> int:
    cargo = read_version(ROOT / "pyrefly" / "Cargo.toml", "package", "version")
    pyproject = read_version(ROOT / "pyrefly" / "pyproject.toml", "project", "version")
    rust_label = read_rust_label(
        ROOT / "crates" / "pyrefly_util" / "src" / "version.rs"
    )
    message = problem(cargo, pyproject, rust_label)
    if message:
        print(message)
        return 1
    print(f"{pyproject} matches Cargo {cargo} and Rust label {rust_label}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
