# Check that a refactoring changes no lineage

Print all the edges before and after the change, and compare the two texts. If nothing differs, each column still
comes from the same columns, in the same way.

```mermaid
%% Drawn by hand
flowchart LR
old["SQL before"] -->|lineage --all| before["before.txt"]
new["SQL after"] -->|lineage --all| after["after.txt"]
before --> diff{"diff"}
after --> diff
diff -->|nothing| same(["The same edges"])
diff -->|a line| read(["Read what moved"])
```

1. **Print the edges before the change.**

   ```sh
   static-sql-lineage lineage --dialect duckdb --all examples/tpch | sort > before.txt
   ```

2. **Refactor.**

3. **Print them again, and compare.**

   ```sh
   static-sql-lineage lineage --dialect duckdb --all examples/tpch | sort > after.txt
   diff before.txt after.txt
   ```

`sort` leaves out what the names of the files alone decide, which is the order of some lines. A line that differs
names the relations and the columns whose edges moved. Here a `count(o.order_key)` became a `count(*)` in
`customer_revenue`:

```text
< customer_revenue <- order_revenue: derive revenue from revenue; derive orders from order_key
---
> customer_revenue <- order_revenue: derive revenue from revenue
```

- **If you moved the logic into a new view**, the lines of that view are new, and those of its readers change.
  Compare what the base columns give instead: `trace --all` of each column of the last relations, before and after.
- **If a `gap` or a `refused` appears on one side alone**, [settle it](settle-what-is-missing.md) before you
  compare.
- **The same edges do not make the same figures.** `a - b` and `b - a` have the same edges. Compare the data too.
