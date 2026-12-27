# Release a version

A push to `main` releases by itself: once every check passes, it raises the last part of the version, makes the
release with its binaries, and publishes the crate. [The release pipeline](../reference/release-pipeline.md) says
what each job does. This page is for what is done by hand.

## Try a change on every system first

Push it to a branch other than `main`. This runs all but the release, on Linux, Windows and macOS.

## Raise another part of the version

Open **Actions**, **CI/CD**, **Run workflow**, on `main`, and choose the `bump`. Or:

```sh
gh workflow run ci-cd.yml --ref main -f bump=minor
```

## Mend a run that failed

```mermaid
%% Drawn by hand
flowchart TD
failed{"Why did it fail?"} -->|"for a reason<br/>outside the code"| again["Run its failed jobs again,<br/>not all of them"]
failed -->|"the code is at fault"| push["Push what mends it"]
failed -->|"crates.io holds<br/>this version already"| nothing(["Nothing is missing"])
```

- **If the reason is outside the code**, run the failed jobs again, not all of them: they keep the version commit,
  and `publish` makes what is missing. Once `main` has moved, a run of all the jobs again fails at once.
- **If the code is at fault**, push what mends it. A version that was not released is passed over.
- **If crates.io refuses a crate that it holds already**, `publish` fails with nothing missing.
- **If the release is there and the crate is not**, look at the secret `CARGO_REGISTRY_TOKEN`: it is missing, or
  crates.io refuses it. Renew it, then run the failed job again.

## Before the next push to `main`

Each release adds a commit to `origin/main`. Take it before your next merge, or the push of that merge is refused:

```sh
git pull --ff-only
```

If you add rules on `main`, let `github-actions[bot]` move it through the API.

## Publish the book

Each push to `main` that changes a page publishes [the book](https://piotr-yuxuan.github.io/static-sql-lineage/)
again.

- **Once, before the first time**, open **Settings**, **Pages**, and choose **GitHub Actions** as the source. Or:

  ```sh
  gh api --method POST repos/piotr-yuxuan/static-sql-lineage/pages -f build_type=workflow
  ```

- **To see it before you push**, make it, and open `target/book/_book/index.html`:

  ```sh
  nix develop .#book -c make book
  ```

- **If a page is missing from the book**, list it in `docs/book/_quarto.yml`. `make book` fails until then, as it
  does for a link to a file or a heading that does not exist.
- **To publish it again without a change**, run the workflow **Book** by hand, on `main`.
