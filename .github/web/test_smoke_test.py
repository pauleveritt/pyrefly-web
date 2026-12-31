# Copyright (c) Meta Platforms, Inc. and affiliates.
#
# This source code is licensed under the MIT license found in the
# LICENSE file in the root directory of this source tree.

"""Cases for the smoke-test checks.

Run them with `python3 -m unittest discover -s .github/web`.
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from smoke_test import page_size_problem, version_label_problem  # noqa: E402


class SmokeCheckTest(unittest.TestCase):
    def test_version_output_has_fork_label(self) -> None:
        self.assertIsNone(
            version_label_problem("pyrefly 1.6.0-dev.5+web.1\n", "1.6.0.dev5+web.1")
        )

    def test_version_output_looks_upstream(self) -> None:
        self.assertIsNotNone(
            version_label_problem("pyrefly 1.6.0-dev.5\n", "1.6.0.dev5+web.1")
        )

    def test_jemalloc_page_size_at_least_os(self) -> None:
        self.assertIsNone(page_size_problem(16384, 16384))
        self.assertIsNone(page_size_problem(65536, 4096))

    def test_jemalloc_page_size_too_small_for_os(self) -> None:
        self.assertIsNotNone(page_size_problem(4096, 16384))

    def test_jemalloc_page_size_not_power_of_two(self) -> None:
        self.assertIsNotNone(page_size_problem(12288, 4096))


if __name__ == "__main__":
    unittest.main()
