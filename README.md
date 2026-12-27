# static-sql-lineage

![Drop a column. What breaks? Find out from the SQL alone.](docs/social-media-preview.png)

**Ask a folder of SQL where a column comes from, what breaks if you drop it, and what
nothing uses.** The answer comes from the text of the SQL alone: no database, no warehouse,
no running pipeline. The answer says what it could not trace, but for
[some known cases](#is-anything-missing-from-an-answer).

It is for whoever must change SQL that already runs, such as a dbt project, through the SQL
that it compiles to, or a SQL Server estate to port to Snowflake. People and agents read its
short text; `--mermaid` draws an answer, and `--json` gives it to a program.

[![CI/CD](https://github.com/piotr-yuxuan/static-sql-lineage/actions/workflows/ci-cd.yml/badge.svg)](https://github.com/piotr-yuxuan/static-sql-lineage/actions/workflows/ci-cd.yml)
[![Latest release](https://img.shields.io/github/v/release/piotr-yuxuan/static-sql-lineage?sort=semver)](https://github.com/piotr-yuxuan/static-sql-lineage/releases/latest)
[![License](https://img.shields.io/github/license/piotr-yuxuan/static-sql-lineage)](https://github.com/piotr-yuxuan/static-sql-lineage/blob/main/LICENSE)
[![Minimum Rust](https://img.shields.io/badge/rust-1.99%2B-informational)](https://github.com/piotr-yuxuan/static-sql-lineage/blob/main/Cargo.toml)
[![Dialects](https://img.shields.io/badge/dialects-Databricks%20%7C%20DuckDB%20%7C%20PostgreSQL%20%7C%20Redshift%20%7C%20Snowflake%20%7C%20T--SQL-blue)](#what-it-reads)

## Five questions, five commands

| Your question | Command |
|---|---|
| [Where does a column come from?](#where-does-a-column-come-from) | `trace` |
| [What breaks if I change a column, or drop it?](#what-breaks-if-i-change-a-column-or-drop-it) | `uses` |
| [What can I delete?](#what-can-i-delete) | `unused` |
| [In what order do the statements run, and which run again after a change?](#in-what-order-do-the-writes-run) | `graph` |
| [What feeds each table, and is anything missing?](#is-anything-missing-from-an-answer) | `lineage` |

## One statement, and what it tells

This T-SQL, from [`examples/legacy-estate/load.sql`](examples/legacy-estate/load.sql),
fills `Sales`:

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

`(contribute)` says that the statement adds to `Sales`, or changes its rows, without defining
it; `skipped: 0`, that no statement of the files was skipped.

The commands follow these arrows from one statement to the next, across files. They print
three words of their own:

- **write**: a statement that fills a table or a view from a query, or changes its rows;
- **relation**: a table or a view;
- **edge**: one of these arrows, from a column to a column that it reaches.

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

`static-sql-lineage --help` says how to read an answer, and `static-sql-lineage help trace`
gives one command in full, with examples.

<details><summary>Without <code>cargo-binstall</code>, from a clone, with Nix, or when macOS says <code>library not found for -liconv</code></summary>

- **Without `cargo-binstall`**: [the latest release](https://github.com/piotr-yuxuan/static-sql-lineage/releases/latest)
  has an archive for each system, which holds the binary. On macOS, download it in a terminal, as
  the system blocks an unsigned program that a browser downloaded:

  ```sh
  curl -fsSL https://github.com/piotr-yuxuan/static-sql-lineage/releases/latest/download/static-sql-lineage-aarch64-apple-darwin.tar.gz | tar -xz
  ```

- **From a clone**: `cargo install --locked --path .`
- **With Nix**: `nix develop`, in the clone, gives Rust.
- **`library not found for -liconv`, on macOS under Nix**: Nix's `cc` does not see the SDK's
  `libiconv`. Set `CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER=/usr/bin/cc`.

</details>

## Ask about your own SQL

Begin with `lineage`, which tells what could not be traced, then ask your question:

```sh
static-sql-lineage lineage --dialect snowflake path/to/sql
```

- **`--dialect` is always needed**: `snowflake`, `tsql`, `duckdb`, `postgresql`, `redshift`
  or `databricks`.
- **A path is a file or a folder**, whose `.sql` files are read at any depth.
- **The columns of your base tables come from their `CREATE TABLE` statements.** Put them
  among the files: a table that nothing describes leaves a `gap`, a place where an edge may be
  missing.
- **`--database` and `--schema` complete short names**, as a `USE` in a script does.

### A dbt project

dbt's compiled files hold queries, which do not say which table each one fills. Its manifest
does, so two [jq](https://jqlang.org) commands make scripts of its models.

<details><summary>The commands, from <code>dbt compile</code> to the first answer</summary>

1. Let dbt write the SQL of each model and the name of its table, in `target/manifest.json`,
   then the columns of every table, in `target/catalog.json`. dbt may connect to your
   warehouse for this; static-sql-lineage does not.

   ```sh
   dbt compile
   dbt docs generate
   ```

2. Make each model a view of one script, and the columns of the tables another:

   ```sh
   jq -r '.nodes[] | select(.resource_type == "model" and .relation_name and .compiled_code)
     | "create view \(.relation_name) as\n\(.compiled_code)\n;"' target/manifest.json > models.sql
   jq -r --slurpfile manifest target/manifest.json '($manifest[0] | .nodes + .sources) as $known
     | [.nodes + .sources | to_entries[] | select($known[.key].relation_name)
       | "create table \($known[.key].relation_name) (\([.value.columns[] | "\"\(.name)\" int"] | join(", ")));"]
     | unique[]' target/catalog.json > columns.sql
   ```

3. Ask, in the dialect of your warehouse:

   ```sh
   static-sql-lineage uses --dialect postgresql stg_orders.amount models.sql columns.sql
   ```

- **Every type in `columns.sql` is `int`**, since only the names count.
- **On Databricks, quote the names of `columns.sql` with backticks**, where the second command
  writes `"`.
- **Without `columns.sql`, a model that reads a source has a gap**, `unknown_relation`, in the
  place of the edges from it.
- **An ephemeral model is a step of each model that reads it**, named `__dbt__cte__<model>`,
  since dbt copies it there.

</details>

## Examples

[`examples/tpch/`](examples/tpch/) holds five DuckDB scripts over the tables of TPC-H: staging
views, marts, reports and a nightly load. Each command runs from the root of a clone.

### Where does a column come from?

`order_revenue.revenue` is computed from `l_discount` and `l_extendedprice` of `lineitem`,
through the view `stg_line`.

```console
$ static-sql-lineage trace --dialect duckdb order_revenue.revenue examples/tpch
order_revenue.revenue, filled by examples/tpch/marts.sql:3:1
1 order_revenue <- stg_line: derive revenue from net_price
2 stg_line <- lineitem: derive net_price from l_discount, l_extendedprice
rows of order_revenue by stg_line: order_key, returned; stg_order: customer_key, order_date, order_key
rows of stg_line by lineitem: l_linestatus
behind these rows alone, 10 more edges (--all), which bring in orders
skipped: 0
```

<details><summary>How to read it</summary>

- **The first line gives the write that fills the relation**, by its file, line and column.
- **A numbered line joins two relations**, the nearest first: the number is the distance from
  the column that you ask about.
- **`rows of` names the columns that only decide which rows there are**, by a filter, a join,
  a grouping, or an order under a limit.
- **`behind these rows alone` counts the edges that lead only to such columns.** `--all`
  prints them.
- **`skipped` counts the statements that are no write**, or that the tool does not read yet,
  such as a procedure. A write that does not parse is `refused` instead.

</details>

<details><summary>The same answer, drawn with <code>--mermaid</code></summary>

```console
$ static-sql-lineage trace --dialect duckdb --mermaid order_revenue.revenue examples/tpch
```

```mermaid
flowchart LR
subgraph c1["stg_line"]
n1["net_price"]
n3["order_key"]
n4["returned"]
end
subgraph c2["order_revenue"]
n2["revenue"]
end
subgraph c3["stg_order"]
n5["customer_key"]
n6["order_date"]
n7["order_key"]
end
subgraph c4["lineitem"]
n8["l_discount"]
n9["l_extendedprice"]
n10["l_linestatus"]
n11["l_orderkey"]
n12["l_returnflag"]
end
subgraph c5["orders"]
n13["o_custkey"]
n14["o_orderstatus"]
n15["o_orderdate"]
n16["o_orderkey"]
end
n1 -->|"derive"| n2
n3 -.->|"rows"| n2
n4 -.->|"rows"| n2
n5 -.->|"rows"| n2
n6 -.->|"rows"| n2
n7 -.->|"rows"| n2
n8 -->|"derive"| n1
n9 -->|"derive"| n1
n10 -.->|"rows"| n1
n10 -.->|"rows"| n3
n11 ==>|"copy"| n3
n10 -.->|"rows"| n4
n12 -->|"derive"| n4
n13 ==>|"copy"| n5
n14 -.->|"rows"| n5
n15 ==>|"copy"| n6
n14 -.->|"rows"| n6
n16 ==>|"copy"| n7
n14 -.->|"rows"| n7
m1>"order_revenue.revenue, filled by examples/tpch/marts.sql:3:1"]
m2>"skipped: 0"]
```

</details>

<details><summary>Ask about a whole table or view, or a column of a CTE</summary>

A relation alone stands for all its columns, and the answer stops one edge away. `--depth 2`
goes one further.

```console
$ static-sql-lineage trace --dialect duckdb customer_revenue examples/tpch
customer_revenue, filled by examples/tpch/marts.sql:15:1
1 customer_revenue <- stg_customer: copy customer_key, customer, nation, region
1 customer_revenue <- order_revenue: derive revenue from revenue; derive orders from order_key
rows of customer_revenue by order_revenue: customer_key; stg_customer: customer, nation, region, customer_key
further on, 49 more edges (--depth), which bring in stg_line, stg_order, customer, nation, region, lineitem, orders
skipped: 0
```

`customer_revenue/paid.amount` would start from the column `amount` of a CTE `paid`. Where a
query has CTEs or derived tables, a line `steps:` names them, each with its place in the file.

</details>

### What breaks if I change a column, or drop it?

Without `lineitem.l_discount`, `stg_line` fails. Seven more writes then lack a column that
holds a value computed from it.

```console
$ static-sql-lineage uses --dialect duckdb lineitem.l_discount examples/tpch
lineitem.l_discount, which no write fills
fail without it (1): stg_line
fail without a column that its value reaches (7): order_revenue, revenue_by_day, supplier_margin, customer_revenue, nation_revenue, top_customers, region_report
1 lineitem -> stg_line: derive net_price, gross_price from l_discount
2 stg_line -> order_revenue: derive revenue from net_price
2 stg_line -> revenue_by_day: derive revenue from net_price
2 stg_line -> supplier_margin: derive margin from net_price
3 order_revenue -> customer_revenue: derive revenue from revenue
4 customer_revenue -> nation_revenue: derive revenue from revenue
4 customer_revenue -> top_customers: copy revenue; derive position from revenue
5 nation_revenue -> region_report: derive revenue, average_order from revenue
rows of top_customers by customer_revenue: revenue
skipped: 0
```

<details><summary>How to read it</summary>

- **`fail without it` lists the writes that name the column**, or take it by its place, even
  where its value goes nowhere, as in an `ORDER BY`.
- **`fail without a column that its value reaches` lists the writes further on**, however far.
- **The numbered lines follow the value** to each column that copies it or is computed from it.
- **`rows of` and `behind these rows alone` tell what the column changes without giving its
  value**, where it decides which rows there are.
- **To drop a whole table or view, ask `graph --after <relation>` too**: a write may depend on
  it and take no value from it, as a view that counts its rows does.

</details>

<details><summary>The same answer, drawn with <code>--mermaid</code></summary>

```console
$ static-sql-lineage uses --dialect duckdb --mermaid lineitem.l_discount examples/tpch
```

```mermaid
flowchart LR
subgraph c1["lineitem"]
n1["l_discount"]
end
subgraph c2["stg_line"]
n2["net_price"]
n3["gross_price"]
end
subgraph c3["order_revenue"]
n4["revenue"]
end
subgraph c4["revenue_by_day"]
n5["revenue"]
end
subgraph c5["supplier_margin"]
n6["margin"]
end
subgraph c6["customer_revenue"]
n7["revenue"]
end
subgraph c7["nation_revenue"]
n8["revenue"]
end
subgraph c8["top_customers"]
n9["region"]
n10["customer"]
n11["revenue"]
n12["position"]
end
subgraph c9["region_report"]
n13["revenue"]
n14["average_order"]
end
n1 -->|"derive"| n2
n1 -->|"derive"| n3
n2 -->|"derive"| n4
n2 -->|"derive"| n5
n2 -->|"derive"| n6
n4 -->|"derive"| n7
n7 -->|"derive"| n8
n7 -.->|"rows"| n9
n7 -.->|"rows"| n10
n7 ==>|"copy"| n11
n7 -->|"derive"| n12
n8 -->|"derive"| n13
n8 -->|"derive"| n14
m1>"lineitem.l_discount, which no write fills"]
m2>"fail without it (1): stg_line"]
m3>"fail without a column that its value reaches (7): order_revenue, revenue_by_day, supplier_margin, customer_revenue, nation_revenue, top_customers, region_report"]
m4>"skipped: 0"]
```

</details>

### What can I delete?

Seven columns are candidates, `stg_line.gross_price` among them: no write mentions them.
Five relations are read by no other write, as the last ones of a project are.

```console
$ static-sql-lineage unused --dialect duckdb examples/tpch
no statement of these files uses what follows, but a dashboard or another query may
a column under a DISTINCT, or in a UNION without ALL, decides the rows of its own relation too
relations that no other write reads (5): revenue_by_day, region_report, top_customers, supplier_margin, nation_party
columns that no write mentions, and that lead to none of these relations (7)
  order_revenue: order_date, line_count
  stg_line: gross_price
  stg_order: priority
  stg_customer: segment
  customer_revenue: customer_key
  nation_revenue: nation
columns that a write mentions, but that lead to none of these relations (0)
skipped: 0
```

`unused` knows the files alone: a dashboard may read what no write does. It lists what the
writes fill, not the columns of your base tables: ask `uses` of one of these.

<details><summary>How to read it</summary>

- **A column that leads to a relation that nothing here reads is kept**, however many writes
  lie between them, since who reads that relation is not known.
- **`columns that a write mentions, but that lead to none of these relations`** cannot go
  before that write is changed.
- **A column under a `DISTINCT`, or in a `UNION` without `ALL`, decides the rows of its own
  relation**: without it, there may be fewer.

</details>

### In what order do the writes run?

Each write comes after those that it depends on, whatever the order of the files. It is also
the order in which to migrate them.

```console
$ static-sql-lineage graph --dialect duckdb examples/tpch
examples/tpch/staging.sql:3:1 stg_line <- lineitem
examples/tpch/staging.sql:16:1 stg_order <- orders
examples/tpch/marts.sql:3:1 order_revenue <- stg_line, stg_order
examples/tpch/staging.sql:25:1 stg_customer <- customer, nation, region
examples/tpch/loads.sql:3:1 revenue_by_day <- stg_customer, stg_line, stg_order
examples/tpch/marts.sql:15:1 customer_revenue <- order_revenue, stg_customer
examples/tpch/reports.sql:3:1 nation_revenue <- customer_revenue
examples/tpch/reports.sql:8:1 region_report <- nation_revenue
examples/tpch/reports.sql:13:1 top_customers <- customer_revenue
examples/tpch/staging.sql:36:1 stg_supplier <- nation, supplier
examples/tpch/marts.sql:27:1 supplier_margin <- partsupp, stg_line, stg_supplier
examples/tpch/marts.sql:37:1 nation_party <- stg_customer, stg_supplier
skipped: 0
```

<details><summary>The same answer, drawn with <code>--mermaid</code></summary>

Here an arrow joins two relations, not two columns, and its label is the place of the write.

```console
$ static-sql-lineage graph --dialect duckdb --mermaid examples/tpch
```

```mermaid
flowchart LR
n1["lineitem"]
n2["stg_line"]
n3["orders"]
n4["stg_order"]
n5["order_revenue"]
n6["customer"]
n7["stg_customer"]
n8["nation"]
n9["region"]
n10["revenue_by_day"]
n11["customer_revenue"]
n12["nation_revenue"]
n13["region_report"]
n14["top_customers"]
n15["stg_supplier"]
n16["supplier"]
n17["partsupp"]
n18["supplier_margin"]
n19["nation_party"]
n1 -->|"examples/tpch/staging.sql:3:1"| n2
n3 -->|"examples/tpch/staging.sql:16:1"| n4
n2 -->|"examples/tpch/marts.sql:3:1"| n5
n4 -->|"examples/tpch/marts.sql:3:1"| n5
n6 -->|"examples/tpch/staging.sql:25:1"| n7
n8 -->|"examples/tpch/staging.sql:25:1"| n7
n9 -->|"examples/tpch/staging.sql:25:1"| n7
n7 -->|"examples/tpch/loads.sql:3:1"| n10
n2 -->|"examples/tpch/loads.sql:3:1"| n10
n4 -->|"examples/tpch/loads.sql:3:1"| n10
n5 -->|"examples/tpch/marts.sql:15:1"| n11
n7 -->|"examples/tpch/marts.sql:15:1"| n11
n11 -->|"examples/tpch/reports.sql:3:1"| n12
n12 -->|"examples/tpch/reports.sql:8:1"| n13
n11 -->|"examples/tpch/reports.sql:13:1"| n14
n8 -->|"examples/tpch/staging.sql:36:1"| n15
n16 -->|"examples/tpch/staging.sql:36:1"| n15
n17 -->|"examples/tpch/marts.sql:27:1"| n18
n2 -->|"examples/tpch/marts.sql:27:1"| n18
n15 -->|"examples/tpch/marts.sql:27:1"| n18
n7 -->|"examples/tpch/marts.sql:37:1"| n19
n15 -->|"examples/tpch/marts.sql:37:1"| n19
m1>"skipped: 0"]
```

</details>

<details><summary>Which writes run again once <code>orders</code> changes?</summary>

```console
$ static-sql-lineage graph --dialect duckdb --after orders examples/tpch
examples/tpch/staging.sql:16:1 stg_order <- orders
examples/tpch/marts.sql:3:1 order_revenue <- stg_line, stg_order
examples/tpch/loads.sql:3:1 revenue_by_day <- stg_customer, stg_line, stg_order
examples/tpch/marts.sql:15:1 customer_revenue <- order_revenue, stg_customer
examples/tpch/reports.sql:3:1 nation_revenue <- customer_revenue
examples/tpch/reports.sql:8:1 region_report <- nation_revenue
examples/tpch/reports.sql:13:1 top_customers <- customer_revenue
skipped: 0
```

`--before <relation>` gives the reverse: the writes that a relation needs.

</details>

### Is anything missing from an answer?

`lineage`, over all your files, tells what could not be traced: `gap`, `refused`, `not_read`,
`replaced_twice`, or a `skipped` other than 0. Before these lines, it counts the edges between
each two relations. Here `reports.sql` is read alone, and nothing in it says which columns
`customer_revenue` has.

```console
$ static-sql-lineage lineage --dialect duckdb examples/tpch/reports.sql
region_report <- nation_revenue: 1 copy, 3 derive, 2 rows
gap: unknown_relation customer_revenue in nation_revenue, top_customers
skipped: 0
```

Run it before you rely on another command. Three things may still pass without a word:

- **`graph` works without columns**: it tells no gap, and it lists writes that the other
  commands refuse.
- **Every command takes `m` and `public.m` for two relations**, so that an answer about one may
  leave out the other. `--schema public` makes them one.
- **No command tells some forms**, such as what a computed column of a `CREATE TABLE` reads.
  [The differences](docs/differences.md) list those that are known.

<details><summary>The lines that say what may be missing, and what to do</summary>

| Line | What it says | What to do |
|---|---|---|
| `gap: unknown_relation x in y` | `y` reads `x`, whose columns nothing gives | add the file that defines `x`, or a `CREATE TABLE` for it |
| `gap: wildcard x in y` | `y` takes the `*` of such an `x` | the same |
| `gap:` and another reason | a name or a clause of a write is not followed | read that write yourself |
| `refused:` | a write or a `CREATE TABLE` that is not read, and why | read it yourself |
| `not_read:` | dynamic SQL, what `OUTPUT ... INTO` puts elsewhere, or a file that is not text | read it yourself |
| `skipped: 3 (EXEC 1, SET 2)` | statements that are no write, or not read yet, by their first words | see whether one of them fills a table |
| `replaced_twice: x by y, z` | two writes define `x` | leave out the one that no longer holds |
| `told apart, though public.s may be the same relation: s` | the files give one name with more parts than the other, and what reads or fills `s` is not in the answer | complete the short names with `--schema` and `--database` |

</details>

## What it prints

| Option | Output |
|---|---|
| none | text, the nearest first, of 4,000 characters at most: what is left out is counted |
| `--all` | the whole text |
| `--mermaid` | a drawing, whole, which GitHub and most viewers of Markdown show |
| `--json` | JSON, whole, for a program |

A program can also send one JSON request on standard input, and get one JSON response:
[the protocol](docs/protocol.md) defines both. The same files give the same answer, and
nothing goes over the network.

## What it reads

- **Six dialects**: Snowflake, T-SQL, DuckDB, PostgreSQL, Redshift and Databricks, each with
  its own rules for quoting and case.
- **Statements that fill a table or a view from a query, or change its rows**: `CREATE VIEW`,
  `ALTER VIEW ... AS`, `CREATE TABLE ... AS SELECT`, `CREATE MATERIALIZED VIEW`, dynamic
  tables, `SELECT ... INTO`, `INSERT ... SELECT`, `UPDATE`, `DELETE` and `MERGE`.
- **Scripts as they are written**: in UTF-8, or in UTF-16 after a byte order mark; and in
  T-SQL, with `GO` batches, SQLCMD lines, bracketed names and no semicolons.

<details><summary>A small SQL Server estate, in the order to migrate it</summary>

[`examples/legacy-estate/`](examples/legacy-estate/) has `GO` batches and no semicolons.

```console
$ static-sql-lineage graph --dialect tsql examples/legacy-estate
examples/legacy-estate/load.sql:1:1 Sales <- OrderLine
examples/legacy-estate/views.sql:1:1 vRegionRevenue <- Sales
examples/legacy-estate/views.sql:6:1 vRegionOrders <- Sales
examples/legacy-estate/report.sql:1:1 vRegionReport <- vRegionOrders, vRegionRevenue
skipped: 0
```

</details>

## What it does not do

- **It does not render Jinja, nor read a dbt project by itself**: give it compiled SQL, as
  [above](#a-dbt-project).
- **It does not translate SQL** from one dialect to another.
- **It does not read stored procedures or the bodies of functions yet**: it counts them as
  skipped. Dynamic SQL is `not_read`, save SSMS's existence check.
- **It does not say what a table's own declaration needs**, as a foreign key or a computed
  column does, and prints no warning of it.
- **It does not read BigQuery or ClickHouse yet.**

## Further reading

- [The protocol](docs/protocol.md): how to call it from a shell or a program, and what each
  line and each field of an answer means.
- [The concepts](docs/concepts.md): the few ideas that it is built on, and where each is
  defined.
- [The decisions](docs/decisions.md): what it is for, and what it leaves out.
