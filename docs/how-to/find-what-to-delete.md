# Find what to delete

List the tables, the views and the columns that nothing in your files uses, then make sure that nobody else does,
and delete them one layer at a time.

```mermaid
%% Drawn by hand
flowchart TD
unused["unused"] --> kinds{"In which list is it?"}
kinds -->|"no other write reads it"| people{"Does a person, a dashboard<br/>or an export read it?"}
kinds -->|"no write mentions it"| people
kinds -->|"a write mentions it"| write["Change that write first"]
write --> people
kinds -->|"may hide a use"| settle["Settle what is missing"]
settle --> unused
people -->|yes| keep(["Keep it"])
people -->|no| delete(["Delete it"])
delete -->|"another layer may show"| unused
```

## List the candidates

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

If the list ends with a `gap`, a `refused`, a `not_read` or statements skipped, one of these may hide a use: [settle
it](settle-what-is-missing.md) first.

## Sort them

- **`relations that no other write reads`**: the last ones of your project, such as reports. Most of them are what
  the project is for. Delete one only if nobody reads it.
- **`columns that no write mentions`**: they can go without a change to another write, once nobody outside reads
  them.
- **`columns that a write mentions`**: change that write first. `uses` names it:

  ```sh
  static-sql-lineage uses --dialect duckdb stg_line.gross_price examples/tpch
  ```

- **A column under a `DISTINCT`, or in a `UNION` without `ALL`**: to drop it may leave fewer rows, though nothing
  fails. Compare the relation before and after.

A column that leads to one of the last relations is not listed, however many writes lie between them.

## Ask outside the files

The tool knows your files alone. Look for each candidate in your dashboards, your exports and, if your warehouse
keeps one, the history of its queries.

## Delete, and ask again

What a deleted column alone used may now be free. Run `unused` again until the list no longer changes.

## If you wonder about a column of a base table

`unused` lists only what your writes fill. Ask `uses` of the column:

```console
$ static-sql-lineage uses --dialect duckdb lineitem.l_comment examples/tpch
lineitem.l_comment, which no write fills
no write mentions it
its value reaches no column
skipped: 0
```
