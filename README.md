# static-sql-lineage

![Drop a column. What breaks? Find out from the SQL alone.](docs/social-media-preview.png)

**Ask a folder of SQL where a column comes from, what breaks if you drop it, and what nothing uses.** The answer
comes from the text of the SQL alone: no database, no warehouse, no running pipeline. The answer says what it could
not trace, but for [some known cases](docs/reference/differences.md#in-silence).

It is for whoever must change SQL that already runs, such as a dbt project, through the SQL that it compiles to, or
a SQL Server estate to port to Snowflake. People and agents read its short text; `--mermaid` draws an answer, and
`--json` gives it to a program.

[![CI/CD](https://github.com/piotr-yuxuan/static-sql-lineage/actions/workflows/ci-cd.yml/badge.svg)](https://github.com/piotr-yuxuan/static-sql-lineage/actions/workflows/ci-cd.yml)
[![Latest release](https://img.shields.io/github/v/release/piotr-yuxuan/static-sql-lineage?sort=semver)](https://github.com/piotr-yuxuan/static-sql-lineage/releases/latest)
[![License](https://img.shields.io/github/license/piotr-yuxuan/static-sql-lineage)](https://github.com/piotr-yuxuan/static-sql-lineage/blob/main/LICENSE)
[![Minimum Rust](https://img.shields.io/badge/rust-1.99%2B-informational)](https://github.com/piotr-yuxuan/static-sql-lineage/blob/main/Cargo.toml)
[![Dialects](https://img.shields.io/badge/dialects-Databricks%20%7C%20DuckDB%20%7C%20PostgreSQL%20%7C%20Redshift%20%7C%20Snowflake%20%7C%20T--SQL-blue)](docs/reference/reading-sql.md)

## Five questions, five commands

| Your question | Command | How to go about it |
|---|---|---|
| Where does a column come from? | `trace` | [Find where a column comes from](docs/how-to/find-where-a-column-comes-from.md) |
| What breaks if I change a column, or drop it? | `uses` | [Change or drop a column](docs/how-to/change-or-drop-a-column.md) |
| What can I delete? | `unused` | [Find what to delete](docs/how-to/find-what-to-delete.md) |
| In what order do the statements run, and which run again after a change? | `graph` | [Find the order to run or migrate writes in](docs/how-to/find-the-order-of-the-writes.md) |
| What feeds each table, and is anything missing? | `lineage` | [Settle what is missing](docs/how-to/settle-what-is-missing.md) |

## One statement, and what it tells

This T-SQL, from [`examples/legacy-estate/load.sql`](examples/legacy-estate/load.sql), fills `Sales`:

```sql
INSERT INTO dbo.Sales (OrderId, Region, Amount)
SELECT OrderId, Region, Quantity * UnitPrice
FROM dbo.OrderLine
WHERE Status = 'shipped'
```

A column of `OrderLine` reaches a column of `Sales` in one of three ways:

| Kind | Arrow | What the column gives | Here |
|---|---|---|---|
| `copy` | thick | its value, unchanged | `OrderId`, `Region` |
| `derive` | plain | its value, to a computation | `Quantity`, `UnitPrice` |
| `rows` | dotted | no value; it decides which rows there are | `Status` |

```console
$ static-sql-lineage trace --dialect tsql --mermaid Sales examples/legacy-estate
```

```mermaid
flowchart LR
subgraph c1["dbo.OrderLine"]
n1["OrderId"]
n3["Status"]
n4["Region"]
n6["Quantity"]
n8["UnitPrice"]
end
subgraph c2["dbo.Sales"]
n2["OrderId"]
n5["Region"]
n7["Amount"]
end
n1 ==>|"copy"| n2
n3 -.->|"rows"| n2
n4 ==>|"copy"| n5
n3 -.->|"rows"| n5
n6 -->|"derive"| n7
n3 -.->|"rows"| n7
n8 -->|"derive"| n7
m1>"Sales, filled by examples/legacy-estate/load.sql:1:1 (contribute)"]
m2>"skipped: 0"]
```

`(contribute)` says that the statement adds to `Sales`, or changes its rows, without defining it; `skipped: 0`, that
no statement of the files was skipped.

The commands follow these arrows from one statement to the next, across files. They print three words of their own:

- **write**: a statement that fills a table or a view from a query, or changes its rows;
- **relation**: a table or a view;
- **edge**: one of these arrows, from a column to a column that it reaches.

### What breaks without a column

Across the four files of that folder, one command says it:

```console
$ static-sql-lineage uses --dialect tsql OrderLine.Quantity examples/legacy-estate
OrderLine.Quantity, which no write fills
fail without it (1): Sales
fail without a column that its value reaches (2): vRegionRevenue, vRegionReport
1 OrderLine -> Sales: derive Amount from Quantity
2 Sales -> vRegionRevenue: derive Revenue from Amount
3 vRegionRevenue -> vRegionReport: copy Revenue; derive AverageOrder from Revenue
skipped: 0
```

`Sales` fails at once, since its query names `Quantity`. Two views further on then lack a value that is computed
from it.

## How it works

```mermaid
%% Drawn by hand
flowchart LR
files["Your files<br/>of SQL"] --> writes["Each statement<br/>that fills a table"]
writes --> edges["The edges<br/>of each one"]
edges --> walk["The edges followed<br/>from file to file"]
walk --> answer(["Your answer"])
files -. "what it cannot read" .-> missing["gap, refused,<br/>not_read, skipped"]
missing -.-> answer
```

It guesses nothing. Where the files do not say which columns a table has, or where a statement is not read, a line
of the answer says so. [What an answer does not know](docs/explanation/what-an-answer-does-not-know.md) explains
these lines.

## Install

On macOS with Apple silicon, and on Linux and Windows with x86-64,
[`cargo-binstall`](https://github.com/cargo-bins/cargo-binstall#installation) downloads the
binary, and needs no Rust. On macOS, `brew install cargo-binstall` installs it.

```sh
cargo-binstall static-sql-lineage
```

The binary goes to `~/.cargo/bin`, which must be on your `PATH`.

Elsewhere, and on a Linux whose glibc is too old for the binary, with Rust 1.99 or later and a C
linker:

```sh
cargo install --locked static-sql-lineage
```

`static-sql-lineage --help` says how to read an answer, and `static-sql-lineage help trace` gives one command in
full, with examples.

<details><summary>Without <code>cargo-binstall</code>, from a clone, with Nix, or when macOS says <code>library not found for -liconv</code></summary>

- **Without `cargo-binstall`**: [the latest release](https://github.com/piotr-yuxuan/static-sql-lineage/releases/latest)
  has an archive for each system, which holds the binary. On macOS, download it in a terminal, as
  the system blocks an unsigned program that a browser downloaded:

  ```sh
  curl -fsSL https://github.com/piotr-yuxuan/static-sql-lineage/releases/latest/download/static-sql-lineage-aarch64-apple-darwin.tar.gz | tar -xz
  ```

- **From a clone**: `cargo install --locked --path .`
- **With Nix**: `nix develop`, in the clone, gives Rust.
- **`library not found for -liconv`, on macOS under Nix**: Nix's `cc` does not see the SDK's `libiconv`. Set
  `CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER=/usr/bin/cc`.

</details>

## Ask about your own SQL

Begin with `lineage`, which tells what could not be traced, then ask your question:

```sh
static-sql-lineage lineage --dialect snowflake path/to/sql
```

- **`--dialect` is always needed**: `snowflake`, `tsql`, `duckdb`, `postgresql`, `redshift` or `databricks`.
- **A path is a file or a folder**, whose `.sql` files are read at any depth.
- **The columns of your base tables come from their `CREATE TABLE` statements.** Put them among the files. [Prepare
  your SQL files](docs/how-to/prepare-your-sql.md) says how.
- **For a dbt project**, two commands make scripts of [what dbt compiles](docs/how-to/ask-about-a-dbt-project.md).

An answer is a short text. `--mermaid` draws it, `--json` gives it whole to a program, and `--all` prints the text
whole.

## Find your way

```mermaid
%% Drawn by hand
flowchart TD
you{"What brings you here?"}
you -->|"I am new to this"| tutorial["<b>Tutorial</b><br/>a lesson, with questions"]
you -->|"I have a task"| howto["<b>How-to guides</b><br/>one for each task"]
you -->|"I need a detail"| reference["<b>Reference</b><br/>commands, JSON, SQL"]
you -->|"I wonder why"| explanation["<b>Explanations</b><br/>to read away from the tool"]
```

The same pages make [a book](https://piotr-yuxuan.github.io/static-sql-lineage/), of which this one is the first.

**Learn**

- [Follow a figure back to its source](docs/tutorials/follow-a-figure.md): a lesson on four small files, with
  fifteen questions and their answers.

**Do one thing**

- Before you ask: [prepare your SQL files](docs/how-to/prepare-your-sql.md), or [make scripts of a dbt
  project](docs/how-to/ask-about-a-dbt-project.md).
- With an answer in hand: [settle what is missing](docs/how-to/settle-what-is-missing.md).
- To understand SQL: [find where a column comes from](docs/how-to/find-where-a-column-comes-from.md).
- To change SQL: [change or drop a column](docs/how-to/change-or-drop-a-column.md), [find what to
  delete](docs/how-to/find-what-to-delete.md), [check that a refactoring changes no
  lineage](docs/how-to/check-a-refactoring.md).
- To run or migrate it: [find the order of the writes](docs/how-to/find-the-order-of-the-writes.md).
- To build on the tool: [call it from a program](docs/how-to/call-it-from-a-program.md).

**Look something up**

- [The command line](docs/reference/commands.md): each command, its options, and each line and field of what it
  prints.
- [The protocol](docs/reference/protocol.md): the request and the response in JSON.
- [How SQL is read](docs/reference/reading-sql.md): the dialects, the names, the statements read, and what is known
  of each table.
- [Where the tool differs from its definitions](docs/reference/differences.md): what is not read yet, and what
  passes in silence.

**Understand why**

- [Why it reads the text alone](docs/explanation/why-the-text-alone.md), and what that costs.
- [How a column reaches another](docs/explanation/how-a-column-reaches-another.md): `copy`, `derive` and `rows`.
- [What an answer does not know](docs/explanation/what-an-answer-does-not-know.md), and how it says so.

**Work on the tool**

- [How the concepts fit together](docs/explanation/how-the-concepts-fit.md), then [their homes, their functions and
  their scenarios](docs/reference/concepts.md).
- [The decisions](docs/decisions.md): what the tool is for, and what it leaves out.
- [Measure a change in cost](docs/how-to/measure-a-change-in-cost.md), with [the
  benchmarks](docs/reference/performance.md).
- [Release a version](docs/how-to/release-a-version.md), with [the release
  pipeline](docs/reference/release-pipeline.md).
- [`AGENTS.md`](AGENTS.md) says how a change is made. `nix develop -c make check` runs every check.

## What it does not do

- **It does not render Jinja, nor read a dbt project by itself**: give it the SQL that dbt compiles.
- **It does not translate SQL** from one dialect to another.
- **It does not read stored procedures or the bodies of functions yet**: it counts them as skipped. Dynamic SQL is
  `not_read`, but for SSMS's existence check.
- **It does not say what a table's own declaration needs**, as a foreign key or a computed column does, and prints
  no warning of it.
- **It does not read BigQuery or ClickHouse yet.**
