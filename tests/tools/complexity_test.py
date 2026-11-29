# SPDX-License-Identifier: EUPL-1.2
"""Tests of scripts/complexity.py: the functions above 10 in rust-code-analysis-cli's JSON."""

import json
import tempfile
import unittest
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path

spec = spec_from_file_location("complexity", Path(__file__).parents[2] / "scripts/complexity.py")
complexity = module_from_spec(spec)
spec.loader.exec_module(complexity)


def space(kind, name, figure, *spaces):
    """A space as rust-code-analysis-cli writes it, with the cyclomatic sum `figure`."""
    return {"kind": kind, "name": name, "metrics": {"cyclomatic": {"sum": figure}}, "spaces": spaces}


class Listed(unittest.TestCase):
    def test_the_functions_above_ten_by_file_and_name_and_none_named_twice(self):
        # A closure counts in its function's sum and is not listed; a type's generics go.
        free = space("function", "free", 11, space("function", "<anonymous>", 12))
        reach = space("impl", "Reach<'q>", 41, space("function", "of", 30), space("function", "at", 10))
        step = space("trait", "Step", 9, space("function", "alias", 13, space("function", "inner", 12)))
        units = [space("unit", "a", 52, free, reach), space("unit", "b", 13, step)]
        with tempfile.TemporaryDirectory() as directory:
            for at, unit in enumerate(units):
                (Path(directory) / f"{at}.json").write_text(json.dumps(unit))
            found = complexity.listed(Path(directory))
            # The unit `b` again: each of its functions is named twice, as two `fmt` of a type may be.
            (Path(directory) / "again.json").write_text(json.dumps(units[1]))
            with self.assertRaisesRegex(ValueError, "two functions are named b Step::"):
                complexity.listed(Path(directory))
        self.assertEqual(found, ["30 a Reach::of", "11 a free", "13 b Step::alias", "12 b Step::inner"])
