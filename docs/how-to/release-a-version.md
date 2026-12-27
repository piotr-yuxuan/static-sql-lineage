# Release a version

A push to `main` releases by itself: once CI succeeds, CD raises the last part of the version.
[The release pipeline](../reference/release-pipeline.md) says what each run does. This page is for what is done by hand.

## Raise another part of the version

Open **Actions**, **CD**, **Run workflow**, on `main`, and choose the `bump`. Or:

```sh
gh workflow run cd.yml --ref main -f bump=minor
```

## Finish a release that was cut short

Run CD again. It makes only the writes that are missing.

## Before the next push to `main`

Each release adds a commit to `origin/main`. Take it first, or the push is refused:

```sh
git pull --ff-only
```

If you add rules on `main`, let `github-actions[bot]` commit through the API.

## Publish the documentation

Each push to `main` that changes a page publishes [the book](https://piotr-yuxuan.github.io/static-sql-lineage/) again.

- **Once, before the first time**, open **Settings**, **Pages**, and choose **GitHub Actions** as the source. Or:

  ```sh
  gh api --method POST repos/piotr-yuxuan/static-sql-lineage/pages -f build_type=workflow
  ```

- **To see it before you push**, make it, and open `target/book/_book/index.html`:

  ```sh
  nix develop .#book -c make book
  ```

- **If a page is missing from the book**, list it in `docs/book/_quarto.yml`: `make book` refuses it until then.
- **To publish it again without a change**, run the workflow **Book** by hand, on `main`.
