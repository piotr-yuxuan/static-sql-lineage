# SPDX-License-Identifier: EUPL-1.2
"""`complexity.py DIRECTORY`: the functions above McCabe's 10, closures counted, in the JSON
that `rust-code-analysis-cli -m -O json -p src -o DIRECTORY` writes, as `make complexity` reads them."""

import json
import re
import sys
from pathlib import Path


def walk(space: dict, owner: str, file: str, figures: dict[str, int]) -> None:
    """Record each function that `space` is or holds, at its larger figure if it is named twice,
    under `owner`, its type without its generics."""
    kind, name = space.get("kind"), space.get("name") or ""
    inner = re.sub(r"<.*", "", name) if kind in ("impl", "trait") else owner
    for child in space.get("spaces", []):
        walk(child, inner, file, figures)
    if kind == "function" and name != "<anonymous>":
        key = f"{file} {owner}::{name}" if owner else f"{file} {name}"
        figures[key] = max(figures.get(key, 0), int(space["metrics"]["cyclomatic"]["sum"]))


def listed(directory: Path) -> list[str]:
    """Each function above 10 under `directory`, as `<figure> <file> <Type::name>`, by file and name."""
    figures: dict[str, int] = {}
    for path in directory.rglob("*.json"):
        unit = json.loads(path.read_text())
        walk(unit, "", unit["name"], figures)
    return [f"{figure} {key}" for key, figure in sorted(figures.items()) if figure > 10]


if __name__ == "__main__":
    sys.stdout.writelines(f"{line}\n" for line in listed(Path(sys.argv[1])))
