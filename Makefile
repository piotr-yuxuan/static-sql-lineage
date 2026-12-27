# SPDX-License-Identifier: EUPL-1.2
# The checks of static-sql-lineage.  Run them from the repository's root in
# `nix develop`, which provides every tool but a C linker.  Four workers by
# default, to keep a laptop cool: `make test CARGO_JOBS=8 TEST_THREADS=8`
# widens them.

CARGO_JOBS ?= 4
TEST_THREADS ?= 4
BASE ?= main
# The Python of the release, of the benchmarks and of their tests, fake-gh without
# an extension.
PYTHON := scripts/commands.py scripts/release.py scripts/bench.py tests/tools tests/bin/fake-gh
export PYTHONDONTWRITEBYTECODE := 1

.PHONY: check fmt clippy licence python workflows four-loops test-python test size bench bench-corpora book

check: fmt clippy licence python workflows four-loops test-python test

fmt:
	@cargo fmt --check

clippy:
	@cargo clippy --locked -j $(CARGO_JOBS) --all-targets -- -D warnings

# Each tracked source and build file opens with its SPDX line: after `// ` in
# Rust, after `# ` elsewhere, and after the shebang of a script that has one.
# The records of four-loops are left out: it writes them, and nobody edits them.
# Either list empty, as outside a git repository, is a failure, not a pass.
licence:
	@status=0; rust=$$(git ls-files '*.rs') && build=$$(git ls-files '*.toml' '*.yml' '*.py' tests/bin Makefile flake.nix ':!.four-loops') \
		&& [ -n "$$rust" ] && [ -n "$$build" ] || { echo "licence: no file to check"; exit 1; }; \
	for file in $$rust; do \
		[ "$$(head -n 1 "$$file")" = "// SPDX-License-Identifier: EUPL-1.2" ] || { echo "$$file: no SPDX line"; status=1; }; \
	done; \
	for file in $$build; do \
		[ "$$(sed -n '1{/^#!/d;};p;q' "$$file")" = "# SPDX-License-Identifier: EUPL-1.2" ] || { echo "$$file: no SPDX line"; status=1; }; \
	done; \
	exit $$status

python:
	@ruff check --no-cache $(PYTHON)

workflows:
	@actionlint

# The entries of the concepts, their claims and the walls between them.  CI has no
# four-loops, and says so.
four-loops:
	@if command -v four-loops >/dev/null; then four-loops check; else echo "four-loops is not installed: entries and walls not checked"; fi

test-python:
	@python3 -m unittest discover -s tests/tools -p '*_test.py'

test:
	@cargo test --locked -j $(CARGO_JOBS) -- --test-threads=$(TEST_THREADS)

# tokei's count of code, as formatted, which AGENTS.md's budgets read: the Rust
# of src/ without src/engine/workaround.rs, of src/engine/workaround.rs (R26) and of tests/, and
# the Python of scripts/ and tests/tools/.  tokei reads the character literal
# '"' as opening a string, so src/ is counted from a copy under target/size/ in
# which each is written '\u{22}'.
TOKEI_CODE := python3 -c 'import json, sys; print(sys.argv[1], json.load(sys.stdin)["Total"]["code"])'
QUOTE_ESCAPED := python3 -c 'import pathlib, sys; q = chr(39); [path.write_text(path.read_text(encoding="utf-8").replace(q + chr(34) + q, q + "\\u{22}" + q), encoding="utf-8") for path in pathlib.Path(sys.argv[1]).rglob("*.rs")]'
size:
	@rm -rf target/size && mkdir -p target/size && cp -r src target/size/ && $(QUOTE_ESCAPED) target/size/src
	@cd target/size && tokei src -t Rust -e workaround.rs -o json | $(TOKEI_CODE) src
	@cd target/size && tokei src/engine/workaround.rs -t Rust -o json | $(TOKEI_CODE) workaround
	@tokei tests -t Rust -o json | $(TOKEI_CODE) tests
	@tokei scripts tests/tools -t Python -o json | $(TOKEI_CODE) python

# The benchmarks of docs/reference/performance.md, on the release build, outside `make check`:
# `make bench SIZES="1000 6000"` compares a plan with its base.  The corpora need the
# network and `nix develop .#bench`, which has duckdb.
SIZES ?= 100 1000 6000
bench:
	@cargo build --release --locked -j $(CARGO_JOBS)
	@python3 scripts/bench.py run --sizes $(SIZES)

bench-corpora:
	@cargo build --release --locked -j $(CARGO_JOBS)
	@python3 scripts/bench.py corpora

# The documentation as a Quarto book, target/book/_book/index.html, in the shell that has
# Quarto: `nix develop .#book -c make book`.  README.md is its index, without its title, which
# is the book's.  Each page is written there under `.qmd`, the ending in which Quarto draws
# Mermaid.  Quarto says nothing of a link to a file or a heading that does not exist, so lychee
# refuses it first, and a page that docs/book/_quarto.yml does not list is refused too.
AS_QMD := sed 's/^```mermaid$$/```{mermaid}/'
PAGES := docs/decisions.md docs/tutorials/*.md docs/how-to/*.md docs/reference/*.md docs/explanation/*.md
book:
	@lychee --offline --include-fragments --no-progress README.md AGENTS.md $(PAGES)
	@mkdir -p target/book/docs && tail -n +2 README.md | $(AS_QMD) > target/book/index.qmd
	@for page in $(PAGES); do \
		grep -q -- "- $$page$$" docs/book/_quarto.yml || { echo "$$page: not listed in docs/book/_quarto.yml"; exit 1; }; \
		mkdir -p "target/book/$${page%/*}" && $(AS_QMD) "$$page" > "target/book/$${page%.md}.qmd"; \
	done
	@cp docs/social-media-preview.png target/book/docs/ && cp docs/book/book.scss docs/book/filter.lua target/book/
	@sed 's/\.md$$/.qmd/' docs/book/_quarto.yml > target/book/_quarto.yml
	@cd target/book && quarto render
