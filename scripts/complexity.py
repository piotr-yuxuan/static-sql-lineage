# SPDX-License-Identifier: EUPL-1.2
"""The functions of src/ above McCabe's 10, closures counted, which `make complexity` compares.

    complexity.py DIRECTORY

DIRECTORY holds rust-code-analysis-cli's JSON of src/, from `-m -O json`.  Each function
above LIMIT is printed as `<figure> <file> <name>`, sorted by its file and its name: its
figure the cyclomatic sum of its whole space, its closures and the spaces nested in it
included; its name `Type::name` for a function of a type's `impl` or a trait, the type
without its generics; the larger figure for a name defined twice.
"""

import json
import re
import sys
from pathlib import Path

LIMIT = 10


def walk(space: dict, owner: str, file: str, figures: dict[str, int]) -> None:
    """Record in `figures` each function that `space` is or holds, by `<file> <name>`, under
    `owner`, the type of the `impl` or the trait that holds `space`, if any."""
    kind, name = space.get("kind"), space.get("name") or ""
    inner = re.sub(r"<.*", "", name) if kind in ("impl", "trait") else owner
    for child in space.get("spaces", []):
        walk(child, inner, file, figures)
    if kind == "function" and name != "<anonymous>":
        key = f"{file} {owner}::{name}" if owner else f"{file} {name}"
        figures[key] = max(figures.get(key, 0), int(space["metrics"]["cyclomatic"]["sum"]))


def listed(directory: Path) -> list[str]:
    """The lines of the functions above LIMIT in the JSON files under `directory`."""
    figures: dict[str, int] = {}
    for path in directory.rglob("*.json"):
        unit = json.loads(path.read_text())
        walk(unit, "", unit["name"], figures)
    return [f"{figure} {key}" for key, figure in sorted(figures.items()) if figure > LIMIT]


if __name__ == "__main__":
    for line in listed(Path(sys.argv[1])):
        print(line)
