# Follow a figure back to its source

In this lesson we take four small files of SQL and learn to say, of any column, where it comes from, what breaks
without it, and what the tool could not see. Along the way we stop at questions. Answer each one in your own words
before you unfold the answer: the next step rests on it.

```mermaid
%% Drawn by hand
flowchart LR
a["1. What do these<br/>files hold?<br/><b>graph</b>"] --> b["2. Where does this<br/>figure come from?<br/><b>trace</b>"] --> c["3. What does each<br/>column give?<br/><b>copy, derive, rows</b>"]
c --> d["4. What breaks<br/>without it?<br/><b>uses</b>"] --> e["5. What can the<br/>tool not see?<br/><b>lineage, unused</b>"] --> f["6. On your own"]
```

## Before we start

We need git, Rust 1.99 or later and a C linker. We take the repository, whose folder `examples/` holds our files,
and build the tool from it:

```sh
git clone https://github.com/piotr-yuxuan/static-sql-lineage
cd static-sql-lineage
cargo install --locked --path .
```

Now we ask for its version:

```sh
static-sql-lineage --version
```

It prints its name and a number. If the shell does not find the command, add `~/.cargo/bin` to your `PATH`, and ask
again. We stay in this folder for the whole lesson, and none of our questions changes a file.

## 1. Meet the files

A shop keeps its orders in SQL Server. Every month its managers read a report: for each region, what the shop earned
and the value of an average order. This month the average looks too low, and somebody asks us what it is made of.

The folder `examples/legacy-estate/` holds the whole story. We begin with `load.sql`:

```sql
INSERT INTO dbo.Sales (OrderId, Region, Amount)
SELECT OrderId, Region, Quantity * UnitPrice
FROM dbo.OrderLine
WHERE Status = 'shipped'
```

**Question 1.** Which table does this statement fill, and which one does it read?

<details><summary>Answer</summary>

It fills `Sales`, and it reads `OrderLine`.

</details>

Two words will serve us from here on. A statement that fills a table or a view from a query is a **write**. A table
or a view, whichever it is, is a **relation**. So this write fills the relation `Sales`.

There are more statements in the other files. Rather than open them all, we ask the tool which writes they hold:

```console
$ static-sql-lineage graph --dialect tsql examples/legacy-estate
examples/legacy-estate/load.sql:1:1 Sales <- OrderLine
examples/legacy-estate/views.sql:1:1 vRegionRevenue <- Sales
examples/legacy-estate/views.sql:6:1 vRegionOrders <- Sales
examples/legacy-estate/report.sql:1:1 vRegionReport <- vRegionOrders, vRegionRevenue
skipped: 0
```

We read the first line from left to right: at line 1, column 1 of `load.sql`, a write fills `Sales` from
`OrderLine`. The arrow points at the relation that is filled. Notice the order, too: each write comes after those
that fill what it reads. The last line says that no statement was left out.

The same answer can be drawn. Add `--mermaid`, and the tool prints a drawing that GitHub shows as a picture:

```console
$ static-sql-lineage graph --dialect tsql --mermaid examples/legacy-estate
```

```mermaid
flowchart LR
n1["dbo.OrderLine"]
n2["dbo.Sales"]
n3["dbo.vRegionRevenue"]
n4["dbo.vRegionOrders"]
n5["dbo.vRegionReport"]
n1 -->|"examples/legacy-estate/load.sql:1:1"| n2
n2 -->|"examples/legacy-estate/views.sql:1:1"| n3
n2 -->|"examples/legacy-estate/views.sql:6:1"| n4
n4 -->|"examples/legacy-estate/report.sql:1:1"| n5
n3 -->|"examples/legacy-estate/report.sql:1:1"| n5
m1>"skipped: 0"]
```

In the drawing the arrows go with the data, from what is read to what is filled.

**Question 2.** A colleague changes what the view `vRegionRevenue` gives. Which writes does this change reach, and
in which order?

<details><summary>Answer</summary>

The view itself, then `vRegionReport`, which reads it. `vRegionOrders` stands beside them and does not depend on the
change. The option `--after` gives the same list:

```console
$ static-sql-lineage graph --dialect tsql --after vRegionRevenue examples/legacy-estate
examples/legacy-estate/views.sql:1:1 vRegionRevenue <- Sales
examples/legacy-estate/report.sql:1:1 vRegionReport <- vRegionOrders, vRegionRevenue
skipped: 0
```

</details>

## 2. Follow a figure back

The average order is a column of the report. Here is the write that fills it, in `report.sql`:

```sql
CREATE VIEW dbo.vRegionReport AS
SELECT r.Region, r.Revenue, r.Revenue / o.Orders AS AverageOrder
FROM dbo.vRegionRevenue AS r
JOIN dbo.vRegionOrders AS o ON o.Region = r.Region
```

And here are the two views that it reads, in `views.sql`:

```sql
CREATE VIEW dbo.vRegionRevenue AS
SELECT Region, SUM(Amount) AS Revenue
FROM dbo.Sales
GROUP BY Region
GO
CREATE VIEW dbo.vRegionOrders AS
SELECT Region, COUNT(OrderId) AS Orders
FROM dbo.Sales
GROUP BY Region
```

**Question 3.** Take a pencil, and go back from `AverageOrder` to `OrderLine`, through these views and `load.sql`.
Which columns of `OrderLine` give it its value?

<details><summary>Answer</summary>

Three: `Quantity` and `UnitPrice`, which make `Amount`, then `Revenue`; and `OrderId`, which is counted as `Orders`.
`Region` and `Status` give no value to the average, though they matter to it. We come to them in a moment.

</details>

We just did by hand what `trace` does. It takes the column, then the files:

```console
$ static-sql-lineage trace --dialect tsql vRegionReport.AverageOrder examples/legacy-estate
vRegionReport.AverageOrder, filled by examples/legacy-estate/report.sql:1:1
1 vRegionReport <- vRegionOrders: derive AverageOrder from Orders
1 vRegionReport <- vRegionRevenue: derive AverageOrder from Revenue
2 vRegionOrders <- Sales: derive Orders from OrderId
2 vRegionRevenue <- Sales: derive Revenue from Amount
3 Sales <- OrderLine: copy OrderId; derive Amount from Quantity, UnitPrice
rows of vRegionReport by vRegionOrders: Region; vRegionRevenue: Region
rows of vRegionOrders by Sales: Region
rows of vRegionRevenue by Sales: Region
rows of Sales by OrderLine: Status
behind these rows alone, 4 more edges (--all)
skipped: 0
```

We read it from the top:

- **The first line** names the column, and the write that fills it.
- **`1 vRegionReport <- vRegionOrders: derive AverageOrder from Orders`**: one step back, `AverageOrder` is computed
  from the column `Orders` of `vRegionOrders`. The next line says the same of `Revenue`.
- **The lines that begin with `2`** are two steps back, in `Sales`.
- **The line that begins with `3`** reaches `OrderLine`, and there are our three columns. No write fills
  `OrderLine`, so the way ends there.
- **`rows of Sales by OrderLine: Status`**: the column `Status` of `OrderLine` gives no value, but it decides which
  rows `Sales` has. Each line that begins with `rows of` is read in this way.
- **`behind these rows alone, 4 more edges (--all)`**: the tool went on behind such columns, and spares us what it
  found there. Add `--all` to see it.
- **`skipped: 0`**: no statement was left out.

Here is the way of the values alone. Put your finger on `AverageOrder`, and follow the arrows backward:

```mermaid
%% Drawn by hand
flowchart LR
subgraph line["OrderLine"]
quantity["Quantity"]
price["UnitPrice"]
id["OrderId"]
end
subgraph sales["Sales"]
amount["Amount"]
sid["OrderId"]
end
subgraph revenue["vRegionRevenue"]
rev["Revenue"]
end
subgraph orders["vRegionOrders"]
ord["Orders"]
end
subgraph report["vRegionReport"]
average["AverageOrder"]
end
quantity -->|derive| amount
price -->|derive| amount
id ==>|copy| sid
amount -->|derive| rev
sid -->|derive| ord
rev -->|derive| average
ord -->|derive| average
```

The tool draws it too, with the columns that decide rows: add `--mermaid` to the command. There are three sorts of
arrow in such a drawing, and they are what we learn next.

## 3. Tell three kinds of edge

An arrow from a column to a column that it reaches is an **edge**. It is of one of three kinds:

| Kind | Arrow | What the first column gives to the second |
|---|---|---|
| `copy` | thick | its value, unchanged |
| `derive` | plain | its value, to a computation |
| `rows` | dotted | no value: it decides which rows there are |

Go back to `load.sql`, at the top of this lesson.

**Question 4.** Of which kind is the edge that leaves each of these columns of `OrderLine`: `OrderId`, `Quantity`
and `Status`?

<details><summary>Answer</summary>

- `OrderId` is a **copy**: the query selects it as it is.
- `Quantity` is a **derive**: it is multiplied by `UnitPrice`.
- `Status` decides **rows**: it stands in the `WHERE` alone, and no column of `Sales` holds it.

The tool says the same of the whole relation:

```console
$ static-sql-lineage trace --dialect tsql Sales examples/legacy-estate
Sales, filled by examples/legacy-estate/load.sql:1:1 (contribute)
1 Sales <- OrderLine: copy OrderId, Region; derive Amount from Quantity, UnitPrice
rows of Sales by OrderLine: Status
skipped: 0
```

`rows of Sales by OrderLine: Status` is how the text gives the edges of the third kind. The word `(contribute)` says
that this write adds rows to a table that exists already.

</details>

**Question 5.** `vRegionOrders` has `COUNT(OrderId) AS Orders`. Is that a copy or a derive?

<details><summary>Answer</summary>

A **derive**. The count is a new value, made from the order numbers. Any function makes a `derive`, and so do a
cast, an operator and a `CASE`. A column that is only renamed stays a `copy`.

</details>

Now we can help the managers, who find the average order too low. `trace` led us to `Orders`, which counts the rows
of `Sales`. The table `OrderLine` has one row for each line of an order: somebody who buys a pen, a book and a lamp
at once makes one order of three lines.

**Question 6.** Suppose that this is the only order of the North, and that it is worth 30. Read `load.sql` and
`vRegionOrders` once more. How many orders does the report count, and what average does it give?

<details><summary>Answer</summary>

It counts three, and gives an average of 10, where 30 is right:

```mermaid
%% Drawn by hand
flowchart LR
subgraph line["OrderLine"]
a["order 7, pen, 5"]
b["order 7, book, 10"]
c["order 7, lamp, 15"]
end
subgraph sales["Sales"]
d["order 7, North, 5"]
e["order 7, North, 10"]
f["order 7, North, 15"]
end
a --> d
b --> e
c --> f
d --> g["COUNT(OrderId) = 3<br/>SUM(Amount) = 30"]
e --> g
f --> g
g --> h["30 / 3 = 10"]
```

`load.sql` puts one row in `Sales` for each line, and `COUNT(OrderId)` counts rows. `COUNT(DISTINCT OrderId)` would
count orders.

The tool did not tell us this: it does not judge the SQL. It told us where each part of the figure comes from, and
the reading was ours.

</details>

**Question 7.** In `vRegionRevenue`, `Region` is selected, and it is also in the `GROUP BY`. What does it give to
the column `Region` of the view, and what to the column `Revenue`?

<details><summary>Answer</summary>

To `Region`, its value: a **copy**. To `Revenue`, no value, but it decides which amounts are summed together:
**rows**. One column can thus reach two others in two ways. The tool says both, one step back:

```console
$ static-sql-lineage trace --dialect tsql vRegionRevenue examples/legacy-estate
vRegionRevenue, filled by examples/legacy-estate/views.sql:1:1
1 vRegionRevenue <- Sales: copy Region; derive Revenue from Amount
rows of vRegionRevenue by Sales: Region
further on, 5 more edges (--depth), which bring in OrderLine
skipped: 0
```

</details>

When we ask about a whole relation, as here, the answer stops one step away, and `further on` counts what lies
behind. `--depth 2` would go one step further.

## 4. Ask what breaks

We turn round. Somebody wants to drop the column `Quantity` of `OrderLine`.

**Question 8.** Which writes fail at once, and which ones can no longer give all their columns?

<details><summary>Answer</summary>

`Sales` fails at once, since its query names `Quantity`. Then `vRegionRevenue` has no `Amount` to sum, and
`vRegionReport` no `Revenue`. `vRegionOrders` only counts orders, and is safe.

</details>

`uses` follows a column forward:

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

- **`fail without it (1)`**: this write names `Quantity`, and fails as soon as the column is gone.
- **`fail without a column that its value reaches (2)`**: these two do not name `Quantity`. They name a column that
  is computed from it, and they fail once that one is gone too.
- **The numbered lines** tell how the value goes on, one step at a time. They are easier to follow in a drawing:

```console
$ static-sql-lineage uses --dialect tsql --mermaid OrderLine.Quantity examples/legacy-estate
```

```mermaid
flowchart LR
subgraph c1["dbo.OrderLine"]
n1["Quantity"]
end
subgraph c2["dbo.Sales"]
n2["Amount"]
end
subgraph c3["dbo.vRegionRevenue"]
n3["Revenue"]
end
subgraph c4["dbo.vRegionReport"]
n4["Revenue"]
n5["AverageOrder"]
end
n1 -->|"derive"| n2
n2 -->|"derive"| n3
n3 ==>|"copy"| n4
n3 -->|"derive"| n5
m1>"OrderLine.Quantity, which no write fills"]
m2>"fail without it (1): Sales"]
m3>"fail without a column that its value reaches (2): vRegionRevenue, vRegionReport"]
m4>"skipped: 0"]
```

Now we ask the same of `Status`:

```console
$ static-sql-lineage uses --dialect tsql OrderLine.Status examples/legacy-estate
OrderLine.Status, which no write fills
fail without it (1): Sales
its value reaches no column
rows of Sales by OrderLine: Status
behind these rows alone, 15 more edges (--all), which bring in vRegionOrders, vRegionRevenue, vRegionReport
skipped: 0
```

The value of `Status` goes nowhere: that is the third line. The last lines say that it decides the rows of `Sales`,
and that fifteen edges lead on from there.

**Question 9.** The third line says that its value reaches no column. Can `Status` be dropped, then? And what would
become of the average order, were somebody to take the `WHERE` away as well?

<details><summary>Answer</summary>

It cannot be dropped: `fail without it (1): Sales` says that the load names it.

Without the `WHERE`, nothing would fail, and that is worse. Orders that never left the shop would enter `Sales`, and
the report would show another average without a word. `rows of Sales by OrderLine: Status` is the line that warns
us: **`fail` tells what stops, and `rows` tells what changes in silence.**

</details>

## 5. See what is missing

An answer is only as good as the files that it comes from. `lineage` tells all that the tool found in them, and then
what it could not:

```console
$ static-sql-lineage lineage --dialect tsql examples/legacy-estate
Sales <- OrderLine: 2 copy, 2 derive, 3 rows
vRegionRevenue <- Sales: 1 copy, 1 derive, 1 rows
vRegionOrders <- Sales: 1 copy, 1 derive, 1 rows
vRegionReport <- vRegionOrders: 1 derive, 3 rows; vRegionRevenue: 2 copy, 1 derive, 2 rows
skipped: 0
```

Each line gives a relation, those that it is filled from, and the number of edges of each kind: `3 rows` is three
edges of the kind `rows`, not three rows of data. After these lines there is only `skipped: 0`. Nothing is missing.

Now we leave out `tables.sql`, which says which columns `OrderLine` and `Sales` have:

```console
$ static-sql-lineage lineage --dialect tsql examples/legacy-estate/load.sql examples/legacy-estate/views.sql examples/legacy-estate/report.sql
vRegionReport <- vRegionOrders: 1 derive, 3 rows; vRegionRevenue: 2 copy, 1 derive, 2 rows
gap: unknown_relation OrderLine in Sales; Sales in Sales, vRegionRevenue, vRegionOrders
skipped: 0
```

Three of the four lines are gone, and a line `gap` stands there. A **gap** is a place where an edge may be missing.
This one has two parts:

- **`OrderLine in Sales`**: the write that fills `Sales` reads `OrderLine`, and no file says which columns
  `OrderLine` has;
- **`Sales in Sales, vRegionRevenue, vRegionOrders`**: nor does any file say which columns `Sales` has, and these
  three writes need to know it.

```mermaid
%% Drawn by hand
flowchart LR
line["OrderLine<br/>columns unknown"] -. "gap" .-> sales["Sales<br/>columns unknown"] -. "gap" .-> views["vRegionRevenue<br/>vRegionOrders"] -->|"9 edges known"| report["vRegionReport"]
```

**Question 10.** With these three files, `trace` says of `Revenue` that no column is found that gives it a value.
Why would it be wrong to conclude that `Revenue` comes from no column?

<details><summary>Answer</summary>

Because the tool does not know, and says so. Look at the last lines:

```console
$ static-sql-lineage trace --dialect tsql vRegionReport.AverageOrder examples/legacy-estate/load.sql examples/legacy-estate/views.sql examples/legacy-estate/report.sql
vRegionReport.AverageOrder, filled by examples/legacy-estate/report.sql:1:1
1 vRegionReport <- vRegionOrders: derive AverageOrder from Orders
1 vRegionReport <- vRegionRevenue: derive AverageOrder from Revenue
rows of vRegionReport by vRegionOrders: Region; vRegionRevenue: Region
no column found that gives a value to: vRegionOrders: Orders; vRegionRevenue: Revenue
gap: unknown_relation Sales in vRegionRevenue, vRegionOrders
skipped: 0
```

`gap: unknown_relation Sales` tells that the way goes on in `Sales`, where the tool cannot follow. **Not found is
not the same as none.** Only an answer without such a line lets us say "none", but for [a few forms of
SQL](../reference/differences.md#in-silence) that the tool is known to pass over.

</details>

So `lineage` is the command to begin with in any new folder, before you rely on the others.

**Question 11.** One command is left, `unused`, which lists what nothing in the files uses. It names one relation.
Which one do you expect, and may we delete it?

<details><summary>Answer</summary>

`vRegionReport`: no other write reads it.

```console
$ static-sql-lineage unused --dialect tsql examples/legacy-estate
no statement of these files uses what follows, but a dashboard or another query may
a column under a DISTINCT, or in a UNION without ALL, decides the rows of its own relation too
relations that no other write reads (1): vRegionReport
columns that no write mentions, and that lead to none of these relations (0)
columns that a write mentions, but that lead to none of these relations (0)
skipped: 0
```

We may not delete it. The managers read it every month, and no file says so. The first line reminds us of it: the
tool knows the files alone. The two lists of columns are empty here: every column of the other relations leads to
the report.

</details>

## 6. Try it on your own

The folder `examples/tpch/` holds twelve writes in DuckDB: views over the orders of a wholesaler, reports, and a
nightly load. You have not seen them, and you have every command that you need. Remember to write
`--dialect duckdb`.

**Question 12.** Is anything missing from what the tool can tell of this folder?

<details><summary>Answer</summary>

No: there is no gap, and `skipped` is 0.

```console
$ static-sql-lineage lineage --dialect duckdb examples/tpch
stg_line <- lineitem: 5 copy, 6 derive, 8 rows
stg_order <- orders: 4 copy, 4 rows
order_revenue <- stg_line: 1 derive, 10 rows; stg_order: 3 copy, 12 rows
stg_customer <- customer: 3 copy, 5 rows; nation: 1 copy, 10 rows; region: 1 copy, 5 rows
revenue_by_day <- stg_customer: 1 copy, 5 rows; stg_line: 1 copy, 1 derive, 5 rows; stg_order: 6 rows
customer_revenue <- order_revenue: 2 derive, 6 rows; stg_customer: 4 copy, 20 rows
nation_revenue <- customer_revenue: 2 copy, 2 derive, 6 rows
region_report <- nation_revenue: 1 copy, 3 derive, 2 rows
top_customers <- customer_revenue: 3 copy, 2 derive, 4 rows
stg_supplier <- nation: 1 copy, 3 rows; supplier: 2 copy, 3 rows
supplier_margin <- partsupp: 1 derive, 6 rows; stg_line: 2 derive, 6 rows; stg_supplier: 2 copy, 7 rows
nation_party <- stg_customer: 2 copy; stg_supplier: 2 copy
skipped: 0
```

</details>

**Question 13.** Which columns of the base tables give `customer_revenue.revenue` its value?

<details><summary>Answer</summary>

`l_discount` and `l_extendedprice`, of `lineitem`. No line fills `lineitem`, so the way ends there.

```console
$ static-sql-lineage trace --dialect duckdb customer_revenue.revenue examples/tpch
customer_revenue.revenue, filled by examples/tpch/marts.sql:15:1
1 customer_revenue <- order_revenue: derive revenue from revenue
2 order_revenue <- stg_line: derive revenue from net_price
3 stg_line <- lineitem: derive net_price from l_discount, l_extendedprice
rows of customer_revenue by order_revenue: customer_key; stg_customer: customer, customer_key, nation, region
rows of order_revenue by stg_line: order_key, returned; stg_order: customer_key, order_date, order_key
rows of stg_line by lineitem: l_linestatus
behind these rows alone, 35 more edges (--all), which bring in customer, nation, region, orders
skipped: 0
```

</details>

**Question 14.** The team of the table `lineitem` wants to drop `l_tax`. What do you tell them?

<details><summary>Answer</summary>

`stg_line` names it, and has to change first. It computes `gross_price` from it, and no write uses that column. So
we may take `gross_price` out of the view, once we know that no dashboard reads it, and then let `l_tax` go.

```console
$ static-sql-lineage uses --dialect duckdb lineitem.l_tax examples/tpch
lineitem.l_tax, which no write fills
fail without it (1): stg_line
1 lineitem -> stg_line: derive gross_price from l_tax
skipped: 0
```

</details>

**Question 15.** Last night's `orders` were wrong, and have been mended. Which writes depend on them, and in which
order? One of them needs care: open `loads.sql`, and say why.

<details><summary>Answer</summary>

Seven writes of the twelve:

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

Six of them are views, which give the right rows by themselves as soon as `orders` is mended. The seventh, in
`loads.sql`, is an `INSERT` into the table `revenue_by_day`. Its rows of last night are still wrong, and to run it
again adds the right ones beside them. The wrong ones have to be deleted first.

</details>

## What we have learned

| We want to know | We run | We read |
|---|---|---|
| whether we can rely on the answers | `lineage` | the lines after the counts: `gap`, `refused`, `not_read`, `skipped` |
| where a column comes from | `trace` | the numbered lines, back to the relations that none of them fills |
| what breaks without a column | `uses` | the two lines that begin with `fail`; then `rows of`, for what changes without failing |
| what depends on a relation, and in which order | `graph --after` | the writes, from top to bottom; a view follows by itself, a load has to run again |
| what nothing uses here | `unused` | the lists, beside what people read outside the files |

If a question stopped you, go back to its step: each stands on its own. If none did, you can now [prepare your own
files](../how-to/prepare-your-sql.md) and ask about them. And if you wonder why an edge is what it is, read [How a
column reaches another](../explanation/how-a-column-reaches-another.md).
