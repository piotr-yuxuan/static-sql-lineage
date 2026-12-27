# Find where a column comes from

Follow a column back, from write to write, to the base tables that give it its value or decide its rows.

```mermaid
%% Drawn by hand
flowchart TD
have{"What do you start from?"}
have -->|"one column"| column["trace relation.column"]
have -->|"a whole table or view"| relation["trace relation"]
have -->|"a column of a CTE"| step["trace relation/cte.column"]
relation -->|"one edge away by default"| depth["--depth 2, 3, ..."]
column --> read["Look for the relations<br/>that no line fills"]
depth --> read
step --> read
read --> gap{"Is there a gap?"}
gap -->|yes| settle["Settle it: the way<br/>goes on further"]
gap -->|no| done(["These are its sources"])
```

## Trace one column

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

- **The first line** gives the write that fills the relation, by its file, its line and its column. Open it there.
- **A numbered line** joins two relations. The number is the distance from your column. The sources are the
  relations that no numbered line fills, at whatever distance: here `lineitem`, by `l_discount` and
  `l_extendedprice`.
- **`rows of`** names the columns that only decide which rows there are, by a filter, a join, a grouping, or an
  order under a limit. If a figure has too many rows or too few, look there.
- **`behind these rows alone`** counts the edges that lead only to such columns. `--all` prints them.

## Trace a whole table or view

A relation stands for all its columns, and the answer stops one edge away:

```console
$ static-sql-lineage trace --dialect duckdb customer_revenue examples/tpch
customer_revenue, filled by examples/tpch/marts.sql:15:1
1 customer_revenue <- stg_customer: copy customer_key, customer, nation, region
1 customer_revenue <- order_revenue: derive revenue from revenue; derive orders from order_key
rows of customer_revenue by order_revenue: customer_key; stg_customer: customer, nation, region, customer_key
further on, 49 more edges (--depth), which bring in stg_line, stg_order, customer, nation, region, lineitem, orders
skipped: 0
```

If you want to go further, say how far: `--depth 2` takes one more edge. As long as a line `further on` ends the
answer, the sources lie behind it: raise `--depth`.

## Trace a column of a CTE

If a query has CTEs or derived tables, a line `steps:` of the answer on its relation names each one, with its place
in the file. Start from a column of one of them:

```sh
static-sql-lineage trace --dialect duckdb customer_revenue/paid.amount sql/
```

## If the name is not found

- **If several relations end with the same name**, the tool lists them. Give one more part: `staging.orders.id`.
- **If no script names it**, the tool gives the names that are like it.

## If you want to show the way

`--mermaid` draws it, for a pull request or a page of Markdown:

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
