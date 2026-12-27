# static-sql-lineage

Helps agents, and people, understand and change a dbt project from its compiled SQL:
where a column comes from, what a change would reach, and how tables relate. The answers
follow fixed rules, cost few tokens, and say what they do not know.

For every column that a SQL statement writes, static-sql-lineage says which columns of
which tables and views reach it, and how: copied, computed, or only used to choose the
rows. It reads SQL text alone, and needs no database, no warehouse and no running
pipeline. Use it also to plan the port of a SQL Server estate to Snowflake, or to give
another tool column lineage over JSON.

[![CI](https://github.com/piotr-yuxuan/static-sql-lineage/actions/workflows/ci.yml/badge.svg)](https://github.com/piotr-yuxuan/static-sql-lineage/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/piotr-yuxuan/static-sql-lineage?sort=semver)](https://github.com/piotr-yuxuan/static-sql-lineage/releases/latest)
[![Licence](https://img.shields.io/github/license/piotr-yuxuan/static-sql-lineage)](https://github.com/piotr-yuxuan/static-sql-lineage/blob/main/LICENSE)
[![Minimum Rust](https://img.shields.io/badge/rust-1.99%2B-informational)](https://github.com/piotr-yuxuan/static-sql-lineage/blob/main/Cargo.toml)
[![Dialects](https://img.shields.io/badge/dialects-Databricks%20%7C%20DuckDB%20%7C%20PostgreSQL%20%7C%20Redshift%20%7C%20Snowflake%20%7C%20T--SQL-blue)](https://github.com/piotr-yuxuan/static-sql-lineage/blob/main/docs/protocol.md)

![static-sql-lineage: the columns of two tables run into a third, marked copy, derive and rows](./docs/social-media-preview.png)

## Features

- **Column-to-column edges, each with its kind**: `copy` passes the value as it is,
  `derive` computes a new value from it, `rows` only decides which rows there are, as
  `WHERE`, `JOIN ... ON` and `GROUP BY` do.
- **Every write that reads relations**: `CREATE VIEW`, `ALTER VIEW ... AS`,
  `CREATE TABLE ... AS SELECT`, `CREATE MATERIALIZED VIEW`, dynamic tables,
  `SELECT ... INTO`, `INSERT ... SELECT`, `UPDATE`, `DELETE` and `MERGE`.
- **Six dialects** in the default build, each with its own rules for quoting and case:
  Snowflake, T-SQL, DuckDB, PostgreSQL, Redshift and Databricks.
- **Scripts as they are written**: folders of `.sql` files; T-SQL's `GO` batches,
  SQLCMD lines, bracketed names and statements without semicolons; UTF-8, or UTF-16
  after a byte order mark; `USE`, and `--database` and `--schema`, to complete short
  names; `CREATE TABLE` declarations for the columns of base tables.
- **Five commands, one question each**: `trace`, where a column comes from; `uses`, what a
  change to a column reaches, and which statements fail without it; `unused`, what could go;
  `graph`, the order to run or to migrate the writes in; `lineage`, every write's edges at once. `trace` and `uses` also start from a whole table
  or view, or from a column of a CTE.
- **Short answers**: 4,000 characters at most, the nearest first, with what is left out
  counted; `--all` prints everything.
- **Unknown is never taken for none**: what it cannot trace is a gap, with its reason;
  a write that does not parse is refused; dynamic SQL, or a file that is not text, is
  `not_read`; any other statement is counted as skipped; and `graph` tells each cycle of
  writes.
- **Output for people and for programs**: short text by default; JSON with `--json`; or a
  drawing with `--mermaid`, which GitHub draws.
- **A protocol for other tools**: one JSON request on standard input, one JSON
  response on standard output.
- **Offline and deterministic**: no network, and the same input gives the same output.

## Install

With Rust 1.99 or later and a C linker:

```sh
cargo install --locked --git https://github.com/piotr-yuxuan/static-sql-lineage
```

In a clone, `nix develop` gives Rust, and `cargo install --locked --path .` installs
from it. On macOS under Nix, `library not found for -liconv` comes from Nix's `cc`,
which does not see the SDK's `libiconv`: set
`CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER=/usr/bin/cc`.

`static-sql-lineage --help` lists the commands, and `static-sql-lineage help trace`
gives one in full, with examples.

## Examples

[`examples/tpch/`](examples/tpch/) holds five DuckDB scripts over the tables of TPC-H:
staging views, marts, reports and a nightly load. Each command runs from the root of a
clone; `--dialect`, which every command needs, names the SQL that the scripts are in:
`snowflake`, `tsql`, `duckdb`, `postgresql`, `redshift` or `databricks`.

### Where does `order_revenue.revenue` come from?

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

After the statement that fills it, a line for each pair of tables or views, the nearest
first, with its distance: which columns are copied, and which are derived, from which.
Then the columns that only decide which rows there are, once for each table or view.
What lies behind these rows alone is counted; `--all` prints it.

<details><summary>As a drawing, with <code>--mermaid</code>: a thick arrow copies, a plain one derives, a dotted one only decides the rows</summary>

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
m1>"skipped: 0"]
```
</details>

### What breaks without `lineitem.l_discount`?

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

First come the statements that name the column, even where it reaches nothing, as in an
`ORDER BY`; then the columns that a change to it reaches.

Last come the things that may hide an answer, if there are any: a `gap` or a refusal of a
statement on the way, a statement that was not read, a view defined twice. With
`skipped: 0` and nothing else there, the answer is whole.

### What is `customer_revenue` made of?

A table or a view alone stands for all its columns, and the walk stops one step away;
`--depth 2` goes a step further.

```console
$ static-sql-lineage trace --dialect duckdb customer_revenue examples/tpch
customer_revenue, filled by examples/tpch/marts.sql:15:1
1 customer_revenue <- stg_customer: copy customer_key, customer, nation, region
1 customer_revenue <- order_revenue: derive revenue from revenue; derive orders from order_key
rows of customer_revenue by order_revenue: customer_key; stg_customer: customer, nation, region, customer_key
further on, 49 more edges (--depth), which bring in stg_line, stg_order, customer, nation, region, lineitem, orders
skipped: 0
```

Where its query has CTEs or derived tables, a line `steps:` names them, each with its
place in the file; `customer_revenue/paid.amount` would start from the column `amount` of
a CTE `paid`.

### What could go?

```console
$ static-sql-lineage unused --dialect duckdb examples/tpch
no statement of these files uses what follows, but a dashboard or another query may
relations that no other statement reads (5): revenue_by_day, region_report, top_customers, supplier_margin, nation_party
columns that no statement names, and that lead to none of these relations (7)
  order_revenue: order_date, line_count
  stg_line: gross_price
  stg_order: priority
  stg_customer: segment
  customer_revenue: customer_key
  nation_revenue: nation
columns that a statement names, but that lead to none of these relations (0)
skipped: 0
```

A column that leads, one statement after another, to a table that nothing here reads is
kept, since what reads that table is not known.

### In what order should the statements run?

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

One line per write: its id (file, line, column), the table or view that it fills, and
what it reads. Each write comes after those it depends on, whatever the files' order.
`skipped` counts the statements that it does not read, such as stored procedures. A
write that does not parse has a line `refused:`, with its place and why.

<details><summary>As a drawing, with <code>--mermaid</code></summary>

```console
$ static-sql-lineage graph --mermaid --dialect duckdb examples/tpch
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

### What does it miss?

```console
$ static-sql-lineage lineage --dialect duckdb examples/tpch/reports.sql
region_report <- nation_revenue: 1 copy, 3 derive, 2 rows
gap: unknown_relation customer_revenue in nation_revenue, top_customers
skipped: 0
```

`lineage` gives how many columns each table or view takes from each other one, then every
gap. Read alone, `reports.sql` does not know `customer_revenue`, so each view that reads
it has a gap: the tool says what it does not know rather than guess.

### What does an answer cost?

A text holds 4,000 characters at most, however large the project: what does not fit is
counted, and `--all` prints it. Names are cut to what tells them apart, and are read back
so. For a program, `--json` prints everything, with each statement's id.

### How do I ask this of a dbt project?

`dbt compile` writes each model's SQL, and the name of its table, in
`target/manifest.json`; `dbt docs generate` writes the columns of every table in
`target/catalog.json`. With [jq](https://jqlang.org), make each model a view of one script,
and the columns of the tables another, then ask as above:

```sh
jq -r '.nodes[] | select(.resource_type == "model" and .relation_name and .compiled_code)
  | "create view \(.relation_name) as\n\(.compiled_code)\n;"' target/manifest.json > models.sql
jq -r --slurpfile manifest target/manifest.json '($manifest[0] | .nodes + .sources) as $known
  | [.nodes + .sources | to_entries[] | select($known[.key].relation_name)
    | "create table \($known[.key].relation_name) (\([.value.columns[] | "\"\(.name)\" int"] | join(", ")));"]
  | unique[]' target/catalog.json > columns.sql
static-sql-lineage uses --dialect postgresql stg_orders.amount models.sql columns.sql
```

A name quoted in `columns.sql` takes backticks in Databricks. The types there are all `int`,
since only the names count. Without that file, a model that reads a source has a gap,
`unknown_relation`, in the place of the edges from it. dbt copies an ephemeral model into each
model that reads it, as a step named `__dbt__cte__<model>`.

### Legacy SQL Server support

[`examples/legacy-estate/`](examples/legacy-estate/) is a small estate in T-SQL, with `GO` batches and no semicolons:

```console
$ static-sql-lineage graph --dialect tsql examples/legacy-estate
examples/legacy-estate/load.sql:1:1 Sales <- OrderLine
examples/legacy-estate/views.sql:1:1 vRegionRevenue <- Sales
examples/legacy-estate/views.sql:6:1 vRegionOrders <- Sales
examples/legacy-estate/report.sql:1:1 vRegionReport <- vRegionOrders, vRegionRevenue
skipped: 0
```

## What it does not do

- It knows nothing of dbt or Jinja: give it compiled SQL, as a script, or as writes of
  [the protocol](docs/protocol.md), each with its target.
- It does not translate SQL from one dialect to another.
- It does not read stored procedures or the bodies of functions yet, and counts them
  as skipped. Dynamic SQL is `not_read`, save SSMS's existence check.
- It does not read BigQuery or ClickHouse yet.

## Further reading

- [The protocol](docs/protocol.md): how to call it, from a shell or a program, and what
  it answers.
- [The concepts](docs/concepts.md): the few ideas that it is built on, and where each is
  defined.
- [The decisions](docs/decisions.md): what it is for, and what it leaves out.
