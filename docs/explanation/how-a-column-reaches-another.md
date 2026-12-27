# How a column reaches another

An edge goes from a column to a column that it reaches, and is of one of three kinds: `copy`, `derive` or `rows`.
This page says why there are three, and why some edges are not of the kind that one would expect.

```mermaid
%% Drawn by hand
flowchart TD
start{"Does the value of the first column<br/>come into the second?"}
start -->|"yes, as it is,<br/>on every row that takes it"| copy(["copy"])
start -->|"yes, through a computation"| derive(["derive"])
start -->|no| rows{"Does it decide which rows<br/>there are, or how they group?"}
rows -->|yes| filter(["rows"])
rows -->|no| none(["no edge"])
```

## Why three kinds, and not one

Take a load of shipped orders:

```sql
insert into sales (order_id, amount)
select order_id, quantity * price from order_line where status = 'shipped'
```

A change to one column of `order_line` does not cost the same as a change to another:

- **`order_id` is renamed or retyped**: `sales.order_id` follows it. The value is the same, so what is true of one
  is true of the other. This is a `copy`.
- **`price` is now in cents**: `sales.amount` is wrong by a hundred, and the computation has to change. This is a
  `derive`.
- **`status` gets a new value, `sent`**: no column of `sales` looks wrong, and rows are missing. This is a `rows`.

A tool that draws one sort of arrow would tell you that `status` matters, and not how. A tool that leaves the third
one out would tell you that it does not matter at all.

## What makes a value computed

**Anything but the value itself, on every row that takes it, makes a `derive`.** An operator does, and a cast, an
aggregate, a `CASE` and any function.

- **`coalesce(amount, 0)` is a `derive`**, though dbt's own lineage calls it a copy. On some rows the value is the
  column's, and on others it is 0: the two columns are no longer equal, and somebody who relied on the nulls is
  wrong.
- **The partition and the order of a window are a `derive`**, as in
  `rank() over (partition by region order by revenue)`. They look like a `group by` and an `order by`, but no row
  goes or comes. They change the number that `rank` gives, so they reach its value.
- **The condition of a `CASE` is a `derive` too**, for the same reason: in `case when paid then amount end`, `paid`
  chooses the value.

## What only decides rows

`WHERE`, the condition of a join, `HAVING`, `QUALIFY`, `IN` and `EXISTS` keep some rows and drop others. The columns
that they read reach every column that their query gives, since each row that is there is there because of them.

- **`GROUP BY` gives two kinds at once.** In `select region, sum(amount) from sales group by region`, the column
  `region` is copied to `region`, and decides which rows are summed in the other.
- **`DISTINCT` does the same**: each column is copied, and decides with the others which rows are one.
- **An `ORDER BY` counts only when it decides something.** Under a `LIMIT` it decides which rows are kept, and gives
  `rows`. Alone it gives no edge: the same rows are there, in another order.
- **The condition of a left join counts on both sides.** The left side keeps all its rows, but a row that meets two
  others appears twice.

## What has no parent

`count(*)` counts rows, and reads no column. So the edge that one might look for from `orders` to a view of
`select count(*) from orders` does not exist, though the view depends on the table. `graph` shows this dependence,
since it joins relations. So does `uses` of the whole table, under `fail without it`. No edge does, since an edge
joins columns.

A constant and `current_date` have no parent either.

## Why one edge for a pair

`region` reaches `region` twice in the example above: it is copied, and it is grouped by. The answer keeps one edge
for each pair of columns, of the first kind that applies in this order: `copy`, `derive`, `rows`. The strongest tie
is what a reader needs to know, and the weaker one adds nothing to it. There is one exception to the word *first*.
Where a `union` copies a column in one branch and computes from it in another, the edge is a `derive`, since the
second column is no longer equal to the first on every row.

Where two loads fill one table, the lineage of the table is that of both. Of two edges for one pair, the first kind
is kept, without this exception: each load has its own rows.

## Steps inside a write

A CTE or a subquery is a step on the way, never an end. The edge goes from table to table, and its *paths* say by
which steps:

```mermaid
%% Drawn by hand
flowchart LR
subgraph s["orders, a table"]
id["id"]
paid["paid"]
end
subgraph step["kept, a CTE"]
kid["id"]
end
subgraph t["report, a view"]
tid["id"]
end
id ==>|copy| kid ==>|copy| tid
paid -.->|rows| kid
```

`paid` decides the rows of the CTE, and through it those of the view: the edge from `paid` to `report.id` is a
`rows`. A way that goes through one computation is a `derive`, however many copies come after it.

## A statement that changes rows

- **`UPDATE t SET a = a + 1`** has an edge from `t.a` to itself: the new value comes from the old one.
- **`DELETE FROM t WHERE k IN (SELECT k FROM u)`** gives `rows` from `u.k` to every column of `t`, since whole rows
  go.
- **`DELETE FROM t WHERE b < 0`** gives no edge. The table decides its own rows, and nothing comes from elsewhere.

The entry of [Answer](../../src/answer/CONCEPT.md) defines the kinds, and [the
scenarios](../reference/concepts.md#answer) hold a case for each rule above.
