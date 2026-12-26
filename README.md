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
- **Five commands, one question each**: `graph`, the order to migrate the writes in;
  `trace`, where a column comes from; `uses`, what a change to a column reaches;
  `outline`, one write in brief; `lineage`, every write's edges at once. `trace` and
  `uses` also start from a column of a CTE, named after its write's id, as in
  `marts.sql:3:1/paid.amount`.
- **Unknown is never taken for none**: what it cannot trace is a gap, with its reason;
  a write that does not parse is refused; dynamic SQL, or a file that is not text, is
  `not_read`; any other statement is counted as skipped; and `graph` tells each cycle of
  writes. With `--fail-on-refusal`, `lineage` exits with status 1 where something is
  refused.
- **Output for people and for programs**: short text by default; JSON, JSON Lines or
  CSV with `--format`; or a drawing, in Mermaid, which GitHub draws, or in DOT, for
  Graphviz. `outline` prints text or JSON only.
- **A protocol for other tools**: one JSON request on standard input, one JSON
  response on standard output; `--describe` gives a build's version, protocols and
  dialects.
- **Offline and deterministic**: no network, and the same input gives the same output.
- **Shell completion** for bash, zsh and fish.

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
gives one in full, with examples. To complete the command line, load the script that
`completions` prints:

```sh
source <(static-sql-lineage completions bash)    # in ~/.bashrc
source <(static-sql-lineage completions zsh)     # in ~/.zshrc, after compinit
static-sql-lineage completions fish | source     # in ~/.config/fish/config.fish
```

## Examples

[`examples/tpch/`](examples/tpch/) holds five DuckDB scripts over the tables of TPC-H:
staging views, marts, reports and a nightly load. Each command runs from the root of a
clone; `--dialect`, which every command needs, names the SQL that the scripts are in:
`snowflake`, `tsql`, `duckdb`, `postgresql`, `redshift` or `databricks`.

### In what order should the writes run?

```console
$ static-sql-lineage graph --dialect duckdb examples/tpch
```

<details><summary>Text output</summary>

```console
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
</details>

<details><summary>Mermaid output</summary>

```console
$ static-sql-lineage graph --format mermaid --dialect duckdb examples/tpch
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

One line per write: its id (file, line, column), the table or view that it fills, and
what it reads. Each write comes after those it depends on, whatever the files' order.
`skipped` counts the statements that it does not read, such as stored procedures. A
write that does not parse has a line `refused:`, with its place and why.

### Where does `order_revenue.revenue` come from?

```console
$ static-sql-lineage trace --dialect duckdb order_revenue.revenue examples/tpch
```

<details><summary>Text output</summary>

One edge per line: from a column to a column, its kind, and the write that makes it.
Each indent goes one step further upstream, until tables that no script fills.

```console
stg_line.net_price -> order_revenue.revenue derive examples/tpch/marts.sql:3:1
stg_line.order_key -> order_revenue.revenue rows examples/tpch/marts.sql:3:1
stg_line.returned -> order_revenue.revenue rows examples/tpch/marts.sql:3:1
stg_order.customer_key -> order_revenue.revenue rows examples/tpch/marts.sql:3:1
stg_order.order_date -> order_revenue.revenue rows examples/tpch/marts.sql:3:1
stg_order.order_key -> order_revenue.revenue rows examples/tpch/marts.sql:3:1
  lineitem.l_discount -> stg_line.net_price derive examples/tpch/staging.sql:3:1
  lineitem.l_extendedprice -> stg_line.net_price derive examples/tpch/staging.sql:3:1
  lineitem.l_linestatus -> stg_line.net_price rows examples/tpch/staging.sql:3:1
  lineitem.l_linestatus -> stg_line.order_key rows examples/tpch/staging.sql:3:1
  lineitem.l_orderkey -> stg_line.order_key copy examples/tpch/staging.sql:3:1
  lineitem.l_linestatus -> stg_line.returned rows examples/tpch/staging.sql:3:1
  lineitem.l_returnflag -> stg_line.returned derive examples/tpch/staging.sql:3:1
  orders.o_custkey -> stg_order.customer_key copy examples/tpch/staging.sql:16:1
  orders.o_orderstatus -> stg_order.customer_key rows examples/tpch/staging.sql:16:1
  orders.o_orderdate -> stg_order.order_date copy examples/tpch/staging.sql:16:1
  orders.o_orderstatus -> stg_order.order_date rows examples/tpch/staging.sql:16:1
  orders.o_orderkey -> stg_order.order_key copy examples/tpch/staging.sql:16:1
  orders.o_orderstatus -> stg_order.order_key rows examples/tpch/staging.sql:16:1
skipped: 0
```
</details>

<details><summary>Mermaid output</summary>

Each table or view is a box of its columns. A thick arrow copies, a plain one derives,
and a dotted one only decides the rows.

```console
$ static-sql-lineage trace --dialect duckdb --format mermaid order_revenue.revenue examples/tpch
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

### What would a change to `lineitem.l_discount` reach?

```console
$ static-sql-lineage uses --dialect duckdb lineitem.l_discount examples/tpch
```

<details><summary>Text output</summary>

```console
lineitem.l_discount -> stg_line.net_price derive examples/tpch/staging.sql:3:1
lineitem.l_discount -> stg_line.gross_price derive examples/tpch/staging.sql:3:1
  stg_line.net_price -> order_revenue.revenue derive examples/tpch/marts.sql:3:1
  stg_line.net_price -> revenue_by_day.revenue derive examples/tpch/loads.sql:3:1
  stg_line.net_price -> supplier_margin.margin derive examples/tpch/marts.sql:27:1
    order_revenue.revenue -> customer_revenue.revenue derive examples/tpch/marts.sql:15:1
      customer_revenue.revenue -> nation_revenue.revenue derive examples/tpch/reports.sql:3:1
      customer_revenue.revenue -> top_customers.region rows examples/tpch/reports.sql:13:1
      customer_revenue.revenue -> top_customers.customer rows examples/tpch/reports.sql:13:1
      customer_revenue.revenue -> top_customers.revenue copy examples/tpch/reports.sql:13:1
      customer_revenue.revenue -> top_customers.position derive examples/tpch/reports.sql:13:1
        nation_revenue.revenue -> region_report.revenue derive examples/tpch/reports.sql:8:1
        nation_revenue.revenue -> region_report.average_order derive examples/tpch/reports.sql:8:1
skipped: 0
```
</details>

After the edges come the things that may hide another one, if there are any: a `gap` or a
refusal of a write on the way, a statement that was not read, a view defined twice. With
`skipped: 0` and nothing else there, the answer is whole.

<details><summary>Mermaid output</summary>

```console
$ static-sql-lineage uses --format mermaid --dialect duckdb lineitem.l_discount examples/tpch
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
m1>"skipped: 0"]
```
</details>

The same edges, walked downstream.

### What does `region_report` do?

A write is named by the id that `graph` printed.

```console
$ static-sql-lineage outline --dialect duckdb examples/tpch/reports.sql:8:1 examples/tpch
```

<details><summary>Text output</summary>

```console
id: examples/tpch/reports.sql:8:1
target: region_report
mode: replace
place: 8:1
columns: region, revenue, average_order
edge: nation_revenue.region -> region_report.region copy
edge: nation_revenue.region -> region_report.revenue rows
edge: nation_revenue.revenue -> region_report.revenue derive
edge: nation_revenue.orders -> region_report.average_order derive
edge: nation_revenue.region -> region_report.average_order rows
edge: nation_revenue.revenue -> region_report.average_order derive
expression: region 9:8 to 9:13
expression: revenue 9:16 to 9:27
expression: average_order 9:41 to 9:66
clause: SELECT 9:1
clause: FROM 10:1
clause: GROUP BY 11:1 to 11:15 reads nation_revenue.region
```
</details>

`mode: replace` says that it replaces its target, as a `CREATE VIEW` does; an `INSERT`
would say `contribute`. Then come where each output column's expression lies, and where
each clause starts, with the columns that a clause choosing rows reads. Where the query
has steps, such as CTEs, a line `step:` gives each, and under an edge a line `via:` gives
the steps that it goes through.

### What does it miss?

```console
$ static-sql-lineage lineage --dialect duckdb examples/tpch/reports.sql
```

<details><summary>Text output</summary>

```console
nation_revenue.region -> region_report.region copy examples/tpch/reports.sql:8:1
nation_revenue.region -> region_report.revenue rows examples/tpch/reports.sql:8:1
nation_revenue.revenue -> region_report.revenue derive examples/tpch/reports.sql:8:1
nation_revenue.orders -> region_report.average_order derive examples/tpch/reports.sql:8:1
nation_revenue.region -> region_report.average_order rows examples/tpch/reports.sql:8:1
nation_revenue.revenue -> region_report.average_order derive examples/tpch/reports.sql:8:1
gap: examples/tpch/reports.sql:3:1 unknown_relation customer_revenue -
gap: examples/tpch/reports.sql:13:1 unknown_relation customer_revenue -
skipped: 0
```
</details>

<details><summary>Mermaid output</summary>

```console
$ static-sql-lineage lineage --format mermaid --dialect duckdb examples/tpch/reports.sql
```

```mermaid
flowchart LR
subgraph c1["nation_revenue"]
n1["region"]
n4["revenue"]
n5["orders"]
end
subgraph c2["region_report"]
n2["region"]
n3["revenue"]
n6["average_order"]
end
n1 ==>|"copy"| n2
n1 -.->|"rows"| n3
n4 -->|"derive"| n3
n5 -->|"derive"| n6
n1 -.->|"rows"| n6
n4 -->|"derive"| n6
m1>"gap: examples/tpch/reports.sql:3:1 unknown_relation customer_revenue -"]
m2>"gap: examples/tpch/reports.sql:13:1 unknown_relation customer_revenue -"]
m3>"skipped: 0"]
```
</details>

Read alone, `reports.sql` does not know `customer_revenue`, so each view that reads it
has a gap: the tool says what it does not know rather than guess. After the reason come
the table and the column concerned, or `-` where there is none.

### How do I ask this of a dbt project?

`dbt compile` writes each model's SQL, and the name of its table, in
`target/manifest.json`. With [jq](https://jqlang.org), make each model a view of one
script, then ask as above:

```sh
dbt compile
jq -r '.nodes[] | select(.resource_type == "model" and .relation_name and .compiled_code)
  | "create view \(.relation_name) as\n\(.compiled_code)\n;"' target/manifest.json > models.sql
static-sql-lineage uses --dialect postgresql shop.core.stg_orders.amount models.sql
```

Name the columns of the tables that the models start from in `create table` statements,
in a file given beside `models.sql`: a model that reads a table without them has a gap,
`unknown_relation`, in the place of the edges from it. In the answers, `models.sql:4:1`
is a place in the script; `graph` gives the table that each such write fills.

### Legacy SQL Server support

[`examples/legacy-estate/`](examples/legacy-estate/) is a small estate in T-SQL, with `GO` batches and no semicolons:

```console
$ static-sql-lineage graph --dialect tsql examples/legacy-estate
examples/legacy-estate/load.sql:1:1 dbo.Sales <- dbo.OrderLine
examples/legacy-estate/views.sql:1:1 dbo.vRegionRevenue <- dbo.Sales
examples/legacy-estate/views.sql:6:1 dbo.vRegionOrders <- dbo.Sales
examples/legacy-estate/report.sql:1:1 dbo.vRegionReport <- dbo.vRegionOrders, dbo.vRegionRevenue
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
