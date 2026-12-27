# The release pipeline

Two workflows of GitHub Actions. Neither holds a check of its own: the checks are in the `Makefile`, and the release
in `scripts/release.py`, which says what it writes.

- **CI**, on a push to any branch and on a pull request from a fork: `nix develop -c make check`. four-loops is not
  installed there, so the entries of the concepts and the walls between them are checked on a laptop alone.
- **CD**, once CI succeeds on a push to `main`, which raises the patch part of the version; or by hand on `main`, with
  the part to raise. One run at a time, and never in a fork.

A release is two writes: the version commit on `main`, made through GitHub's API so that GitHub signs it, which sets
the version in `Cargo.toml` and `Cargo.lock` and says `[skip ci]`; then the release `X.Y.Z`, with its tag on that
commit, and for notes the files changed since the release before.

## What a run decides

A run makes only the writes that are missing, so that a second one finishes a run cut short.

| What it finds | What it does | Status |
|---|---|---|
| `main` is at the commit | both writes | 0 |
| `main` has moved, and the next commit is a version commit | the release, if it is missing | 0 |
| `main` has moved, and the next commit is no version commit | nothing: the newer push's run releases | 0 |
| `main` is at a version commit with no release, by hand | the release alone: run it again to raise the version | 0 |
| by hand, and CI has not succeeded on what `main` holds | nothing | 2 |
| a version malformed, or not the same in both files; a tag that exists already, or on another commit | nothing | 2 |
| git or GitHub refuses a call, or takes over 120 s | nothing more | 2 |

## By hand

To raise a version, open **Actions**, **CD**, **Run workflow**, on `main`, and choose the `bump`. Or:

```sh
gh workflow run cd.yml --ref main -f bump=minor
```

Each release adds a commit to `origin/main`: a local `main` runs `git pull --ff-only` before its next merge, or the
push of that merge is refused. Rules on `main`, if any are added, must let `github-actions[bot]` commit through the
API.
