# SPDX-License-Identifier: EUPL-1.2
"""Tests of scripts/complexity.py: the functions above 10 in rust-code-analysis-cli's JSON."""

import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

spec = importlib.util.spec_from_file_location("complexity", ROOT / "scripts" / "complexity.py")
complexity = importlib.util.module_from_spec(spec)
spec.loader.exec_module(complexity)


def space(kind, name, figure, *spaces):
    """A space as rust-code-analysis-cli writes it, with the cyclomatic sum `figure`."""
    return {"kind": kind, "name": name, "metrics": {"cyclomatic": {"sum": figure}}, "spaces": spaces}


class Listed(unittest.TestCase):
    def test_the_functions_above_ten_by_file_and_name(self):
        # A closure counts in its function's sum and is not listed; a type's generics go.
        free = space("function", "free", 11, space("function", "<anonymous>", 12))
        reach = space("impl", "Reach<'q>", 41, space("function", "of", 30), space("function", "at", 10))
        step = space("trait", "Step", 9, space("function", "alias", 13, space("function", "inner", 12)))
        units = [space("unit", "src/a.rs", 52, free, reach), space("unit", "src/b.rs", 13, step)]
        with tempfile.TemporaryDirectory() as directory:
            for at, unit in enumerate(units):
                (Path(directory) / f"{at}.json").write_text(json.dumps(unit))
            found = complexity.listed(Path(directory))
        expected = ["30 src/a.rs Reach::of", "11 src/a.rs free", "13 src/b.rs Step::alias"]
        self.assertEqual(found, [*expected, "12 src/b.rs Step::inner"])


if __name__ == "__main__":
    unittest.main()
