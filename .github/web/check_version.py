# Copyright (c) Meta Platforms, Inc. and affiliates.
#
# This source code is licensed under the MIT license found in the
# LICENSE file in the root directory of this source tree.

"""Check that the fork's two versions agree before a release is built.

The Python distribution version in `pyrefly/pyproject.toml` is the upstream
version in `pyrefly/Cargo.toml` with a `+web.N` local label on it. This checks
that the label is present and well formed, and that the versions agree once
both are in PEP 440 form, which `scripts/version_helpers.py` owns. A rebase
that moves one and not the other, or a version that lost the fork's label,
fails here.
"""

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

from version_helpers import to_pypi  # noqa: E402

LOCAL_LABEL = re.compile(r"^web\.\d+$")


def split_local(version: str) -> tuple[str, str | None]:
    """The version without its `+local` label, and the label when it has one."""
    base, plus, label = version.partition("+")
    return base, (label if plus else None)


def problem(cargo: str, pyproject: str) -> str | None:
    """Why the two versions do not agree, or `None` when they do."""
    base, label = split_local(pyproject)
    if label is None:
        return f"{pyproject} has no `+web.N` label"
    if not LOCAL_LABEL.match(label):
        return f"{pyproject} has the label `{label}`, not `web.N`"
    try:
        same = to_pypi(cargo) == to_pypi(base)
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


def main() -> int:
    cargo = read_version(ROOT / "pyrefly" / "Cargo.toml", "package", "version")
    pyproject = read_version(ROOT / "pyrefly" / "pyproject.toml", "project", "version")
    message = problem(cargo, pyproject)
    if message:
        print(message)
        return 1
    print(f"{pyproject} matches the Cargo version {cargo}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
