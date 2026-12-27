# Find the order to run or migrate writes in

`graph` puts each write after those that fill what it reads, whatever the order of your files. It is the order to
run them in, and the order to migrate them in.

```mermaid
%% Drawn by hand
flowchart TD
need{"What do you need?"} -->|"the whole order"| all["graph"]
need -->|"what a change reaches"| after["graph --after relation"]
need -->|"what a relation needs"| before["graph --before relation"]
all --> check{"Does it say cycle<br/>or replaced_twice?"}
after --> check
before --> check
check -->|yes| choose["Settle these first"]
check -->|no| run(["Go from top to bottom"])
```

## Get the whole order

This is a small SQL Server estate, with `GO` batches and no semicolons:

```console
$ static-sql-lineage graph --dialect tsql examples/legacy-estate
examples/legacy-estate/load.sql:1:1 Sales <- OrderLine
examples/legacy-estate/views.sql:1:1 vRegionRevenue <- Sales
examples/legacy-estate/views.sql:6:1 vRegionOrders <- Sales
examples/legacy-estate/report.sql:1:1 vRegionReport <- vRegionOrders, vRegionRevenue
skipped: 0
```

It needs no list of columns: a dump without its tables will do.

If the project is large, the text gives layers in the place of writes. The writes of one layer can run or be
migrated side by side, but for those that fill the same relation and those of a cycle: keep their order. `--all`
lists every write.

## Get what a change reaches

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

A view follows by itself, unless it is materialized: refresh that one if your database does not. Run again, in this
order, the writes that fill tables; an `INSERT` adds its rows once more, so that the old ones have to be deleted
first.

## Get what one relation needs

To migrate one report first, take only what it needs:

```console
$ static-sql-lineage graph --dialect duckdb --before top_customers examples/tpch
examples/tpch/staging.sql:3:1 stg_line <- lineitem
examples/tpch/staging.sql:16:1 stg_order <- orders
examples/tpch/marts.sql:3:1 order_revenue <- stg_line, stg_order
examples/tpch/staging.sql:25:1 stg_customer <- customer, nation, region
examples/tpch/marts.sql:15:1 customer_revenue <- order_revenue, stg_customer
examples/tpch/reports.sql:13:1 top_customers <- customer_revenue
skipped: 0
```

The base tables are on the right of the arrows, and no line fills them: load them before all else.

## Settle what has no order

- **`cycle: a.sql:1:1, a.sql:4:1 of v1, v2`**: these writes read each other, and none can come first. If they are
  views, one of the files is out of date, since no database holds two views that read each other. If one is a load
  that adds rows, run it first: it can start from what its target holds.
- **`replaced_twice: v by a.sql:2:1, b.sql:1:1`**: two writes define `v`. Leave out the file whose definition no
  longer holds.
- **`refused: load.sql:2:1 ...`**: this statement has no place in the order. Read it yourself, and add it by hand.
- **`skipped: 3 (CREATE PROCEDURE 3)`**: the writes inside a procedure are not in the order.

## Hand the order to a program

```sh
static-sql-lineage graph --dialect duckdb --json examples/tpch | jq -r '.writes[].id'
```
