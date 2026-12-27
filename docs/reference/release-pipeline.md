# The release pipeline

Workflows of GitHub Actions, which hold no rule of their own: the checks and the book are in the `Makefile`, and the
release in `scripts/release.py`, which says what it writes. [Release a version](../how-to/release-a-version.md) says what
is done by hand.

```mermaid
%% Drawn by hand
flowchart LR
branch["a push<br/>to a branch"] --> ci
push["a push<br/>to main"] --> ci["<b>CI</b><br/>make check"]
ci -->|"succeeds, on main"| cd["<b>CD</b><br/>scripts/release.py"]
hand["by hand,<br/>with a bump"] --> cd
cd --> version["the version commit"] --> release["the release X.Y.Z,<br/>with its tag"]
push -->|"that changes a page"| book["<b>Book</b><br/>make book"] --> pages["GitHub Pages"]
```

| Workflow | When it runs | What it runs |
|---|---|---|
| **CI** | on a push to any branch, and on a pull request from a fork | `nix develop -c make check`. four-loops is not installed there, so that the entries of the concepts and the walls between them are checked on a laptop alone |
| **CD** | once CI succeeds on a push to `main`, which raises the patch part of the version; or by hand on `main`, with the part to raise. One run at a time, and never in a fork | `scripts/release.py` |
| **Book** | on a push to `main` that changes a page, or what makes the book; or by hand on `main`. One run at a time, and never in a fork | `nix develop .#book -c make book`, then publishes `target/book/_book/` on GitHub Pages |

## What a release is

A release is two writes:

1. **the version commit on `main`**, made through GitHub's API so that GitHub signs it. It sets the version in
   `Cargo.toml` and `Cargo.lock`, and says `[skip ci]`;
2. **the release `X.Y.Z`**, with its tag on that commit, and for notes the files changed since the release before.

## What a run of CD decides

A run makes only the writes that are missing, so that a second one finishes a run cut short.

| What it finds | What it does | Status |
|---|---|---|
| `main` is at the commit | both writes | 0 |
| `main` has moved, and the next commit is a version commit | the release, if it is missing | 0 |
| `main` has moved, and the next commit is no version commit | nothing: the run of the newer push releases | 0 |
| `main` is at a version commit with no release, by hand | the release alone: run it again to raise the version | 0 |
| by hand, and CI has not succeeded on what `main` holds | nothing | 2 |
| a version malformed, or not the same in both files; a tag that exists already, or on another commit | nothing | 2 |
| git or GitHub refuses a call, or takes over 120 s | nothing more | 2 |

## What the book is

`docs/book/_quarto.yml` lists its pages: `README.md` is its index, each folder of `docs/` a part, and
[the decisions](../decisions.md) an appendix. A link to a file that is no page leads to GitHub.
