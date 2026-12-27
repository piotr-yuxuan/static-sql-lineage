# Change or drop a column

Find every write that a change to a column reaches before you make it: those that fail, those that lack a value, and
those whose rows change without failing.

```mermaid
%% Drawn by hand
flowchart TD
start(["You want to change a column"]) --> lineage["lineage:<br/>is anything missing?"]
lineage --> uses["uses relation.column"]
uses --> fail["<b>fail without it</b><br/>mend these writes first"]
uses --> further["<b>fail without a column<br/>that its value reaches</b><br/>mend these after"]
uses --> rows["<b>rows of ... by</b><br/>nothing fails:<br/>compare the figures"]
fail --> change["Make the change"]
further --> change
rows --> change
change --> after["graph --after relation:<br/>bring these up to date"]
```

## See what the answer may leave out

```sh
static-sql-lineage lineage --dialect duckdb examples/tpch
```

If it prints a `gap`, a `refused` or a `not_read`, [settle it](settle-what-is-missing.md) first, or read these
writes yourself.

## Ask what uses the column

Here somebody wants to drop `l_discount` from `lineitem`:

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

## Mend what the answer names, in this order

1. **The writes that fail without it**, one here: `stg_line`. They name the column, or take it by its place, even
   where its value goes nowhere, as in an `ORDER BY`.

2. **The writes that fail without a column that its value reaches**, seven here. If `stg_line` keeps its columns,
   computed otherwise, they need no change. If it loses one, follow the numbered lines: each names the columns to
   mend, the nearest first.

3. **The figures of the relations after `rows of`.** The column decides which rows they have, so that a new value,
   or a filter taken away, changes them and nothing fails. If a line `behind these rows alone` follows, `--all`
   prints what it counts.

## Ask who reads them outside your files

The tool knows your files alone. For each relation that the answer names, ask whether a dashboard, an export or a
person reads the column that goes.

## Bring up to date what depends on it

```console
$ static-sql-lineage graph --dialect duckdb --after lineitem examples/tpch
examples/tpch/staging.sql:3:1 stg_line <- lineitem
examples/tpch/marts.sql:3:1 order_revenue <- stg_line, stg_order
examples/tpch/loads.sql:3:1 revenue_by_day <- stg_customer, stg_line, stg_order
examples/tpch/marts.sql:15:1 customer_revenue <- order_revenue, stg_customer
examples/tpch/reports.sql:3:1 nation_revenue <- customer_revenue
examples/tpch/reports.sql:8:1 region_report <- nation_revenue
examples/tpch/reports.sql:13:1 top_customers <- customer_revenue
examples/tpch/marts.sql:27:1 supplier_margin <- partsupp, stg_line, stg_supplier
skipped: 0
```

- **A view** gives its new rows by itself, once its text is mended. A materialized one may have to be refreshed.
- **A table that a write fills** keeps its old rows until that write runs again. If the write is an `INSERT`, delete
  the rows that it will bring again first: `revenue_by_day` is such a one here.

## If you drop a whole table or view

Ask both commands of the relation:

```sh
static-sql-lineage uses --dialect duckdb --all stg_order examples/tpch
static-sql-lineage graph --dialect duckdb --after stg_order examples/tpch
```

`graph` lists writes that `uses` leaves out: those that depend on the relation and take no value from it, as a view
over a view that counts its rows.

## If the column is made inside a query

Name the CTE or the derived table after the relation. Here a query of yours fills `customer_revenue` from a CTE
named `paid`:

```sh
static-sql-lineage uses --dialect duckdb customer_revenue/paid.amount sql/
```

## If you want your reviewers to see it

Paste the drawing into the pull request, between a line that holds three backticks and the word `mermaid` and a line
that holds three backticks. GitHub shows it as a picture.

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
