# The release pipeline

One workflow of GitHub Actions, **CI/CD**, which holds no rule of its own: the checks are in the `Makefile`, and the
release in `scripts/release.py`, which says what it writes. It runs on a push to any branch and on a pull request from
a fork; on a push to `main`, never in a fork, it also releases.

| Job | What it does | It waits for |
|---|---|---|
| `version` | on `main`, makes the version commit, on no branch yet | nothing |
| `check` | on Linux: `make check` in `nix develop`, then builds the crate as packaged | `version` |
| `test` | on Windows and on macOS: `cargo test` | `version` |
| `build` | on Linux, Windows and macOS: the binary of a release, and its archive | `version` |
| `publish` | on `main`: the release with its archives, then the crate on crates.io | all the others |

The version is settled first so that the tests and the builds run at the same time, and on the very commit that is
released. That commit adds the next version to `Cargo.toml` and `Cargo.lock`, and nothing else. GitHub makes it, and so
signs it. Where any of the first four jobs fails, `main` does not move and nothing is released. `publish` writes in this
order: `main`, the release, the crate.

Every job runs on GitHub's `latest` image. `check` takes the Rust of the flake; `test` and `build`, the stable one.
four-loops is not installed on any, so the entries of the concepts, their claims, which Alloy checks, and the walls
between them are checked on a laptop alone.

A push to a branch other than `main` runs all but the release: it is how to try a change on Windows and on macOS.

## What a run on main releases

A push to `main` raises the patch part of the version. One run at a time: a newer push waits, and takes the place of one
that waits already.

| What `publish` finds | What it does |
|---|---|
| `main` is at the commit pushed | moves `main`, makes the release and its tag, publishes the crate |
| `main` has moved, without the version commit | nothing: the run of the newer push releases |
| `main` holds the version commit, from a run cut short | what is missing |
| the version's tag is on another commit; or git or GitHub refuses a call, or takes over 120 s | fails, and writes nothing more |

The notes of a release are the files changed since the release before. crates.io holds sources alone: `cargo-binstall`
finds the binaries from the crate's `repository` and the names of the archives.

The secret `CARGO_REGISTRY_TOKEN` is a token of crates.io with the scopes `publish-new` and `publish-update`, limited to
the crate `static-sql-lineage`. Without it, the release is made and the crate is not published. crates.io lets a version
be yanked, never replaced.

## By hand

To raise another part of the version, open **Actions**, **CI/CD**, **Run workflow**, on `main`, and choose the `bump`. Or:

```sh
gh workflow run ci-cd.yml --ref main -f bump=minor
```

Where a run failed for a reason outside the code, run its failed jobs again, not all of them: they keep the version
commit, and `publish` makes what is missing. Once `main` has moved, a run of all the jobs again fails at once. A crate
that crates.io holds already is refused, and `publish` then fails with nothing missing. Where the code is at fault, push
what mends it: a version that was not released is passed over.

Each release adds a commit to `origin/main`: a local `main` runs `git pull --ff-only` before its next merge, or the
push of that merge is refused. Rules on `main`, if any are added, must let `github-actions[bot]` move it through the API.
