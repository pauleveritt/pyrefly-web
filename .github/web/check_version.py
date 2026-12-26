# Copyright (c) Meta Platforms, Inc. and affiliates.
#
# This source code is licensed under the MIT license found in the
# LICENSE file in the root directory of this source tree.

"""Check that the fork's two versions agree before a release is built.

The Python distribution version in `pyrefly/pyproject.toml` is the upstream
version in `pyrefly/Cargo.toml` with a `+web.N` label on it. They are written
in PEP 440 and semver spellings, so both are reduced to one form before the
comparison. A rebase that moves one and not the other fails here.
"""

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def base(version: str) -> str:
    """The version without its local label, in dot-separated PEP 440 spelling."""
    return re.sub(r"\.dev\.", ".dev", version.split("+", 1)[0].replace("-", "."))


def read_version(path: Path, *keys: str) -> str:
    table = tomllib.loads(path.read_text())
    for key in keys:
        table = table[key]
    return table


def main() -> int:
    cargo = read_version(ROOT / "pyrefly" / "Cargo.toml", "package", "version")
    pyproject = read_version(ROOT / "pyrefly" / "pyproject.toml", "project", "version")
    if base(cargo) != base(pyproject):
        print(f"{pyproject} does not match the Cargo version {cargo}")
        return 1
    print(f"{pyproject} matches the Cargo version {cargo}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
