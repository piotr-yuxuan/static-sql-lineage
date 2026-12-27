# SPDX-License-Identifier: EUPL-1.2
"""Make a release, in the two jobs of the workflow CI/CD that may write.

    prepare   before the tests and the builds: the version commit, made on GitHub but on no
              branch, so that what is tested and built is what is released.  To the commit
              checked out, it adds the next version, in Cargo.toml's [package] and in the
              package's own entry in Cargo.lock, every other byte kept.  GitHub signs it.
    publish   once they have all passed, in a checkout of the version commit: main moved to
              it, then the release X.Y.Z, with its tag on it and the archives given.  It
              makes only what is missing, so that the job can run again; and nothing where
              main has moved without it, as the run of the newer push releases.

The version and the notes are pure functions; the rest reads git and calls gh.  It needs
Python 3.11 or later, git and gh, and runs at the root of a checkout with every tag.
docs/reference/release-pipeline.md describes it.

The environment: GH_TOKEN, for gh; GITHUB_REPOSITORY, GITHUB_SERVER_URL and GITHUB_OUTPUT,
from the runner.  `prepare` writes the output `commit`, and `publish` the output `version`
where there is a release.

Status 0: done, or nothing to do, which it says.  Status 2, with one line on standard error:
an input is malformed, or git or GitHub refused a call, did not answer in time, or answered
something else.  No write follows the failure.
"""

import argparse
import importlib.util
import json
import os
import re
import subprocess
import sys
from collections.abc import Collection, Mapping, Sequence
from pathlib import Path

BRANCH = "main"
MANIFEST, LOCK = "Cargo.toml", "Cargo.lock"
# The files of a version commit, and the only ones.
VERSION_FILES = (MANIFEST, LOCK)
NUMBERS = r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
VERSION = re.compile(NUMBERS)
# Where each file writes the version, its group 2: the `version` key of Cargo.toml's
# [package] table, and the entry of Cargo.lock that has no `source`, the package's own.  A
# line of a multi-line string in [package] that starts with `version = "` would be taken for
# the key: this repository's Cargo.toml has none.
VERSION_LINES = {
    MANIFEST: re.compile(
        rb'^(\[package\]\n(?:[^\[\n][^\n]*\n|\n)*?)version = "([^"\n]*)"$', re.MULTILINE
    ),
    LOCK: re.compile(
        rb'^(\[\[package\]\]\nname = "static-sql-lineage"\n)version = "([^"\n]*)"\n(?!source = )',
        re.MULTILINE,
    ),
}
# The parts of a version, in the order of its numbers.
BUMPS = ("major", "minor", "patch")
# What names a commit or a tree in git.
HASH = re.compile(r"[0-9a-f]{40}")
# Seconds that one call of git or gh may last. The job's `timeout-minutes` bounds the run.
COMMAND_TIMEOUT_SECONDS = 120
CHANGES = {"A": "Added", "D": "Removed"}
# scripts/commands.py, found by this script's path, whether CD runs it or its tests load it.
_SPEC = importlib.util.spec_from_file_location("commands", Path(__file__).with_name("commands.py"))
commands = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(commands)


class ReleaseError(commands.ScriptError):
    """An input that cannot be trusted as written."""


def version_line(path: str, text: bytes) -> re.Match[bytes]:
    """The one place where the file at `path`, of text `text`, writes the version."""
    found = list(VERSION_LINES[path].finditer(text))
    if len(found) != 1:
        message = f"{path} has {len(found)} versions of the package, not one"
        raise ReleaseError(message)
    return found[0]


def current_version(texts: Mapping[str, bytes]) -> str:
    """The version that Cargo.toml and Cargo.lock agree on, from their texts by path."""
    versions = {
        path: version_line(path, texts[path])[2].decode(errors="replace") for path in VERSION_FILES
    }
    if len(set(versions.values())) != 1:
        message = f"{MANIFEST} holds {versions[MANIFEST]!r} and {LOCK} {versions[LOCK]!r}"
        raise ReleaseError(message)
    if not VERSION.fullmatch(versions[MANIFEST]):
        message = f"{MANIFEST} holds the version {versions[MANIFEST]!r}, not MAJOR.MINOR.PATCH"
        raise ReleaseError(message)
    return versions[MANIFEST]


def next_version(current: str, tags: Collection[str], bump: str) -> str:
    """The version to release after `current`, as `bump` asks.

    The part that `bump` names is raised and the parts after it go back to zero, though
    never below 0.1.0, so that the first release from 0.0.0 is 0.1.0.  A version that has
    its tag already is never given twice.
    """
    raised = BUMPS.index(bump)
    numbers = [int(number) for number in VERSION.fullmatch(current).groups()]
    numbers = max([*numbers[:raised], numbers[raised] + 1, *[0] * (2 - raised)], [0, 1, 0])
    version = ".".join(str(number) for number in numbers)
    if version in tags:
        message = f"the tag {version} exists already"
        raise ReleaseError(message)
    return version


def release_notes(changes: Sequence[tuple[str, str]], compare: str | None) -> str:
    """The notes of a release in Markdown, from the diff since the release before.

    `changes` holds what `git diff --name-status` says: a status letter and a path.
    `compare` is the link to that comparison, and None for a first release.
    """
    if compare is None:
        return "First release.\n"
    if not changes:
        return f"No file changed.\n\nFull difference: {compare}\n"
    rows = [
        "| {} | `{}` |".format(CHANGES.get(status, "Changed"), path.replace("|", "\\|"))
        for status, path in changes
    ]
    return "\n".join(["| Change | File |", "|---|---|", *rows, "", f"Full difference: {compare}", ""])


def with_version(path: str, text: bytes, version: str) -> bytes:
    """The text of the file at `path` with the package's version at `version`, every other byte kept."""
    start, end = version_line(path, text).span(2)
    return text[:start] + version.encode() + text[end:]


def run(*command: str, stdin: bytes = b"") -> bytes:
    """What a command prints; any failure stops the release."""
    return commands.output(command, COMMAND_TIMEOUT_SECONDS, stdin)


def commits(*names: str) -> list[str]:
    """The hash of each commit or tree that git names so."""
    return run("git", "rev-parse", *names).decode().split()


def make(repository: str, kind: str, body: object) -> str:
    """The hash of the object that GitHub makes of `body`, `kind` being `trees` or `commits`."""
    path = ("gh", "api", "--method", "POST", f"repos/{repository}/git/{kind}")
    reply = run(*path, "--input", "-", "--jq", ".sha", stdin=json.dumps(body).encode())
    made = reply.decode().strip()
    if not HASH.fullmatch(made):
        message = f"unexpected reply: the new object of {kind} is {made!r}"
        raise ReleaseError(message)
    return made


def write_output(name: str, value: str) -> None:
    """Give the workflow the output `name` of this step."""
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as outputs:
        outputs.write(f"{name}={value}\n")


def prepare(repository: str, bump: str) -> str:
    """Make the version commit on the commit checked out, and say so."""
    texts = {path: Path(path).read_bytes() for path in VERSION_FILES}
    tags = run("git", "tag", "--list").decode().split()
    version = next_version(current_version(texts), tags, bump)
    # An earlier attempt of this run moved main, and `publish` would take its commit for a newer push.
    held = {path: run("git", "show", f"refs/remotes/origin/{BRANCH}:{path}") for path in VERSION_FILES}
    if current_version(held) == version:
        message = f"{BRANCH} holds {version} already: run again only the failed jobs of its run"
        raise ReleaseError(message)
    base, tree = commits("HEAD", "HEAD^{tree}")
    files = [
        {
            "path": path,
            "mode": "100644",
            "type": "blob",
            "content": with_version(path, text, version).decode(),
        }
        for path, text in texts.items()
    ]
    # With no author given, GitHub signs the commit as its own bot's.
    message = f"Version {version}\n\n[skip ci]"
    tree = make(repository, "trees", {"base_tree": tree, "tree": files})
    commit = make(repository, "commits", {"message": message, "tree": tree, "parents": [base]})
    write_output("commit", commit)
    return f"prepared {version} as {commit}"


def publish(repository: str, server: str, archives: Sequence[str]) -> str:
    """Move main to the version commit checked out and release it, and say so."""
    version = current_version({path: Path(path).read_bytes() for path in VERSION_FILES})
    commit, base = commits("HEAD", "HEAD^")
    remote = f"refs/remotes/origin/{BRANCH}"
    run("git", "fetch", "--quiet", "--tags", "origin", f"+refs/heads/{BRANCH}:{remote}")
    (head,) = commits(remote)
    if head == base:
        # GitHub refuses it if main has moved since it was read, as it is then no fast-forward.
        reference = f"repos/{repository}/git/refs/heads/{BRANCH}"
        run("gh", "api", "--method", "PATCH", reference, "--raw-field", f"sha={commit}")
    elif run("git", "merge-base", commit, head).decode().strip() != commit:
        return f"{BRANCH} has moved past {base}: the run of the newer push releases"
    tags = run("git", "tag", "--list").decode().split()
    if version not in tags:
        numbers = tuple(map(int, version.split(".")))
        released = [tuple(map(int, tag.split("."))) for tag in tags if VERSION.fullmatch(tag)]
        changes, compare = [], None
        if earlier := [found for found in released if found < numbers]:
            previous = ".".join(map(str, max(earlier)))
            difference = ("diff", "--name-status", "--no-renames", "-z", previous, base)
            fields = run("git", *difference).decode().split("\0")[:-1]
            changes = list(zip(fields[::2], fields[1::2], strict=True))
            compare = f"{server}/{repository}/compare/{previous}...{version}"
        notes = release_notes(changes, compare).encode()
        named = ("--repo", repository, "--target", commit, "--title", version)
        run("gh", "release", "create", version, *archives, *named, "--notes-file", "-", stdin=notes)
    elif commits(f"refs/tags/{version}^{{commit}}") != [commit]:
        message = f"the tag {version} is on another commit than the version commit"
        raise ReleaseError(message)
    write_output("version", version)
    return f"released {version} on {commit}"


def main() -> int:
    """Run one of the two steps: 0 when done or when there is nothing to do, 2 otherwise."""
    parser = argparse.ArgumentParser(prog="release", allow_abbrev=False)
    steps = parser.add_subparsers(dest="step", required=True)
    steps.add_parser("prepare").add_argument("bump", choices=BUMPS)
    steps.add_parser("publish").add_argument("archives", nargs="+")
    given = parser.parse_args()
    repository, server = os.environ["GITHUB_REPOSITORY"], os.environ["GITHUB_SERVER_URL"]
    try:
        if given.step == "prepare":
            said = prepare(repository, given.bump)
        else:
            said = publish(repository, server, given.archives)
    except (commands.ScriptError, subprocess.TimeoutExpired, OSError, UnicodeError) as error:
        print(f"release: {error}", file=sys.stderr)
        return 2
    print(f"release: {said}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
