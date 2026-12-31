# Copyright (c) Meta Platforms, Inc. and affiliates.
#
# This source code is licensed under the MIT license found in the
# LICENSE file in the root directory of this source tree.

"""Cases for the fork version check.

Run them with `python3 -m unittest discover -s .github/web`.
"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from check_version import problem  # noqa: E402


class VersionCheckTest(unittest.TestCase):
    def test_matching_pair(self) -> None:
        self.assertIsNone(problem("1.6.0-dev.5", "1.6.0.dev5+web.1", "+web.1"))

    def test_matching_stable_pair(self) -> None:
        self.assertIsNone(problem("1.7.0", "1.7.0+web.2", "+web.2"))

    def test_rust_label_mismatch(self) -> None:
        self.assertIsNotNone(problem("1.6.0-dev.5", "1.6.0.dev5+web.1", "+web.2"))

    def test_rust_label_missing_plus(self) -> None:
        self.assertIsNotNone(problem("1.6.0-dev.5", "1.6.0.dev5+web.1", "web.1"))

    def test_cargo_drift(self) -> None:
        self.assertEqual(
            problem("1.6.0-dev.6", "1.6.0.dev5+web.1", "+web.1"),
            "1.6.0.dev5+web.1 does not match the Cargo version 1.6.0-dev.6",
        )

    def test_missing_label(self) -> None:
        self.assertEqual(
            problem("1.6.0-dev.5", "1.6.0.dev5", "+web.1"),
            "1.6.0.dev5 has no `+web.N` label",
        )

    def test_other_label(self) -> None:
        self.assertEqual(
            problem("1.6.0-dev.5", "1.6.0.dev5+other.9", "+web.1"),
            "1.6.0.dev5+other.9 has the label `other.9`, not `web.N`",
        )

    def test_non_ascii_digit_in_label(self) -> None:
        self.assertEqual(
            problem("1.6.0-dev.5", "1.6.0.dev5+web.\u0661", "+web.1"),
            "1.6.0.dev5+web.\u0661 has the label `web.\u0661`, not `web.N`",
        )

    def test_trailing_newline_in_label(self) -> None:
        self.assertEqual(
            problem("1.7.0", "1.7.0+web.1\n", "+web.1"),
            "1.7.0+web.1\n has the label `web.1\n`, not `web.N`",
        )


if __name__ == "__main__":
    unittest.main()
