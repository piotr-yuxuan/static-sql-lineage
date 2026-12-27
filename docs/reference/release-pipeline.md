# The release pipeline

Two workflows of GitHub Actions, beside [that of the benchmarks](performance.md), which hold no rule of their own:
the checks and the book are in the `Makefile`, and the release in `scripts/release.py`, which says what it writes.
[Release a version](../how-to/release-a-version.md) says what is done by hand.

- **CI/CD** runs on a push to any branch and on a pull request from a fork. On a push to `main`, never in a fork, it
  also releases.
- **Book** runs on a push to `main` that changes a page or what makes the book, and by hand on `main`, never in a
  fork.

```mermaid
%% Drawn by hand
flowchart LR
push["a push"] --> version["<b>version</b><br/>on main, the<br/>version commit"]
version --> check["<b>check</b><br/>make check, on Linux"]
version --> test["<b>test</b><br/>Windows, macOS"]
version --> build["<b>build</b><br/>three binaries"]
check --> publish["<b>publish</b>, on main<br/>main, the release,<br/>the crate"]
test --> publish
build --> publish
push -->|"to main,<br/>of a page"| book["<b>Book</b><br/>make book"] --> pages["GitHub Pages"]
```

## The jobs of CI/CD

| Job | What it does | It waits for |
|---|---|---|
| `version` | on `main`, makes the version commit, on no branch yet | nothing |
| `check` | on Linux: `make check` in `nix develop`, then builds the crate as packaged | `version` |
| `test` | on Windows and on macOS: `cargo test` | `version` |
| `build` | on Linux, Windows and macOS: the binary of a release, and its archive | `version` |
| `publish` | on `main`: the release with its archives, then the crate on crates.io | all the others |

- **The version is settled first**, so that the tests and the builds run at the same time, and on the very commit
  that is released.
- **The version commit adds the next version** to `Cargo.toml` and `Cargo.lock`, and nothing else. GitHub makes it,
  and so signs it.
- **Where any of the first four jobs fails**, `main` does not move and nothing is released.
- **`publish` writes in this order**: `main`, the release, the crate.
- **Every job runs on GitHub's `latest` image.** `check` takes the Rust of the flake; `test` and `build`, the stable
  one.
- **four-loops is installed on none**, so that the entries of the concepts, their claims, which Alloy checks, and
  the walls between them are checked on a laptop alone.

## What a run on `main` releases

A push to `main` raises the patch part of the version. One run at a time: a newer push waits, and takes the place of
one that waits already.

| What `publish` finds | What it does |
|---|---|
| `main` is at the commit pushed | moves `main`, makes the release and its tag, publishes the crate |
| `main` has moved, without the version commit | nothing: the run of the newer push releases |
| `main` holds the version commit, from a run cut short | what is missing |
| the tag of the version is on another commit; or git or GitHub refuses a call, or takes over 120 s | fails, and writes nothing more |

The notes of a release are the files changed since the release before.

## What crates.io holds

- **The sources alone.** `cargo-binstall` finds the binaries from the crate's `repository` and the names of the
  archives.
- **The README, and a link to the book**, from `documentation` in `Cargo.toml`. crates.io hosts no other page.
- **A version for good**: it can be yanked, never replaced.

The secret `CARGO_REGISTRY_TOKEN` is a token of crates.io with the scopes `publish-new` and `publish-update`,
limited to the crate `static-sql-lineage`. Without it, the release is made and the crate is not published.

## The book

Book runs `nix develop .#book -c make book`, then publishes `target/book/_book/` on GitHub Pages, one run at a time.
It does not wait for CI/CD: a page that fails a check is published all the same, until the push that mends it.
`make book` refuses a link to a file or a heading that does not exist, and a page that is not listed. It does not
try the addresses of the web. `docs/book/_quarto.yml` lists its pages: `README.md` is its index, each folder of
`docs/` a part, and [the decisions](../decisions.md) an appendix. A link to a file that is no page leads to GitHub.
