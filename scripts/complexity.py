# SPDX-License-Identifier: EUPL-1.2
"""The functions of src/ above McCabe's 10, closures counted, which `make complexity` compares.

    complexity.py DIRECTORY

DIRECTORY holds rust-code-analysis-cli's JSON of src/, from `-m -O json`.
"""

import json
import re
import sys
from pathlib import Path

LIMIT = 10


def listed(units: list[dict]) -> list[str]:
    """The lines `<figure> <file> <name>` of the functions above LIMIT in `units`, the spaces of
    the files, by file and name: a function's figure is the cyclomatic sum of its whole space;
    its name is `Type::name` in a type's `impl` or a trait, the type without its generics."""
    figures: dict[str, int] = {}
    for unit in units:
        # Each space with the type of the `impl` or the trait that holds it, if any.
        pending = [(unit, "")]
        while pending:
            space, owner = pending.pop()
            kind, name = space.get("kind"), space.get("name") or ""
            inner = re.sub(r"<.*", "", name) if kind in ("impl", "trait") else owner
            pending.extend((child, inner) for child in space.get("spaces", []))
            if kind == "function" and name != "<anonymous>":
                key = f"{unit['name']} {owner}::{name}" if owner else f"{unit['name']} {name}"
                figures[key] = max(figures.get(key, 0), int(space["metrics"]["cyclomatic"]["sum"]))
    return [f"{figure} {key}" for key, figure in sorted(figures.items()) if figure > LIMIT]


if __name__ == "__main__":
    for line in listed([json.loads(path.read_text()) for path in Path(sys.argv[1]).rglob("*.json")]):
        print(line)
