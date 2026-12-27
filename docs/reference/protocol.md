# The protocol

A program sends one request in JSON on standard input, reads one response in JSON on standard output, and the tool
exits. Status 0 comes with a response. Status 2 comes with none, for a request that is [refused as a
whole](#a-request-refused-as-a-whole), and standard error says why on one line.

```sh
static-sql-lineage < request.json
```

A request and a script are read alike: [How SQL is read](reading-sql.md) says how names compare, which statements
are writes and, under [*What the catalog knows*](reading-sql.md#what-the-catalog-knows), which columns each relation
has.

## The request

```json
{
  "protocol": 1,
  "dialect": "snowflake",
  "defaults": {"database": "DB", "schema": "STAGING"},
  "catalog": [{"relation": "DB.RAW.ORDERS", "columns": ["ID", "AMOUNT_CENTS"]}],
  "writes": [
    {"id": "model.shop.stg_orders", "target": "STG_ORDERS",
     "sql": "select id as order_id, amount_cents / 100 as amount from raw.orders where amount_cents > 0"},
    {"id": "model.shop.orders", "target": "ORDERS",
     "sql": "select o.order_id, p.method from stg_orders o join payments p on p.order_id = o.order_id"}
  ]
}
```

| Field | Required | What it holds |
|---|---|---|
| `protocol` | yes | `1` |
| `dialect` | yes | one of [the dialects](reading-sql.md#dialects) of the build |
| `defaults` | no | a `database` and a `schema`, each one identifier. A schema may come alone, a database may not. They complete each name of a relation that has fewer than three parts, in the catalog, in a target and in the SQL of a write |
| `catalog` | no | the relations known before the first write: each a `relation`, a bare name of one to three parts, and its `columns`, at least one, each one identifier |
| `writes` | yes | the writes, in any order |
| `writes[].id` | yes | a text of the caller's, unique in the request, which the answer repeats |
| `writes[].target` | yes | the relation that the write fills, a bare name. Several writes may have one target |
| `writes[].sql` | yes | one query, whose rows the target becomes, or one [statement that writes the target](reading-sql.md#statements-that-are-writes) |

Every name is SQL text, read and [compared by the rules of the dialect](reading-sql.md#names).

### A request refused as a whole

The first of these that applies refuses the request:

1. it is larger than 512 MiB;
2. its bytes are not UTF-8;
3. its text is not JSON;
4. its `protocol` is missing, or is not 1;
5. a field is unknown, missing or of the wrong type, in any object;
6. the build lacks its dialect;
7. a default is not one identifier, or a database comes without a schema;
8. a relation or a target is not a bare name, or has text around it;
9. a column is not one identifier;
10. a relation of the catalog has no column;
11. two relations of the catalog, or two columns of one, name the same;
12. two writes have one `id`.

## The response

One answer for each write, in the order of the request:

```mermaid
%% Drawn by hand
flowchart LR
response["<b>response</b><br/>protocol"] --> answer["<b>answer</b>, one for each write<br/>write, columns, expressions"]
answer --> steps["<b>steps</b><br/>kind, name, place"]
answer --> edges["<b>edges</b><br/>parent, child, kind"]
edges --> paths["<b>paths</b>, each a list of hops<br/>step, column, kind"]
paths -.->|index| steps
answer --> clauses["<b>clauses</b><br/>keyword, place, end, reads"]
answer --> mentions["<b>mentions</b><br/>relation, column"]
answer --> gaps["<b>gaps</b><br/>reason, relation, column, detail"]
answer --> refusal["<b>refusal</b><br/>null, or reason and detail"]
```

For the request above:

```json
{
  "protocol": 1,
  "answers": [
    {
      "write": "model.shop.stg_orders",
      "columns": ["order_id", "amount"],
      "expressions": [["1:8", "1:9"], ["1:24", "1:41"]],
      "steps": [],
      "edges": [
        {"parent": {"relation": "DB.RAW.ORDERS", "column": "AMOUNT_CENTS"},
         "child": {"relation": "STG_ORDERS", "column": "order_id"}, "kind": "rows",
         "paths": []},
        {"parent": {"relation": "DB.RAW.ORDERS", "column": "ID"},
         "child": {"relation": "STG_ORDERS", "column": "order_id"}, "kind": "copy",
         "paths": []},
        {"parent": {"relation": "DB.RAW.ORDERS", "column": "AMOUNT_CENTS"},
         "child": {"relation": "STG_ORDERS", "column": "amount"}, "kind": "derive",
         "paths": []}
      ],
      "clauses": [
        {"keyword": "WHERE", "place": "1:69", "end": "1:90",
         "reads": [{"relation": "DB.RAW.ORDERS", "column": "AMOUNT_CENTS"}]}
      ],
      "mentions": [{"relation": "DB.RAW.ORDERS", "column": "AMOUNT_CENTS"},
                   {"relation": "DB.RAW.ORDERS", "column": "ID"}],
      "gaps": [],
      "refusal": null
    },
    {
      "write": "model.shop.orders",
      "columns": ["order_id", "method"],
      "expressions": [["1:8", "1:17"], ["1:20", "1:27"]],
      "steps": [],
      "edges": [
        {"parent": {"relation": "STG_ORDERS", "column": "order_id"},
         "child": {"relation": "ORDERS", "column": "order_id"}, "kind": "copy",
         "paths": []},
        {"parent": {"relation": "STG_ORDERS", "column": "order_id"},
         "child": {"relation": "ORDERS", "column": "method"}, "kind": "rows",
         "paths": []}
      ],
      "clauses": [
        {"keyword": "ON", "place": "1:63", "end": "1:88",
         "reads": [{"relation": "STG_ORDERS", "column": "order_id"}]}
      ],
      "mentions": [{"relation": "STG_ORDERS", "column": "order_id"}],
      "gaps": [
        {"reason": "unknown_relation", "relation": "payments", "column": null,
         "detail": "unknown to the catalog"}
      ],
      "refusal": null
    }
  ]
}
```

A *place* is `<line>:<column>` in the `sql` of the write, both from 1, counted in characters. An *end* is the place
of a last character.

### `write`

The `id` of the write.

### `columns`

The output columns of the write, in order, each named as its query, or the column list of its statement, names it.

- **`null` where they are not all known**, or where the write is refused. [An edge may exist all the
  same](reading-sql.md#a-star-over-a-relation-that-nobody-describes).
- **For a statement that contributes to its target**, those columns of the target that it writes, in the target's
  order; `null` where the catalog does not know the target.

### `expressions`

Where the expression of each output column starts and ends, without its alias: `[<place>, <end>]`, in the order of
`columns`. `null` where one is not placed, and for a statement that contributes to its target.

### `steps`

The CTEs, derived tables, subqueries and branches of set operations in the query of the write, in the order of their
places, those without one last.

| Field | What it holds |
|---|---|
| `kind` | `cte`, `derived_table`, `subquery` or `branch` |
| `name` | the name as the write spells it, or `null` |
| `place` | that of the name of a CTE; else that of the word that opens the step: `SELECT`, `FROM`, or the `VALUES` of a derived table with an alias; `null` where the step's own scope writes no name, as `(select 1)` |

### `edges`

One edge for each pair of columns, in the order of the child columns, which `columns` gives where it is not `null`,
then by the relation and the column of the parent.

| Field | What it holds |
|---|---|
| `parent` | a `relation` and a `column`, spelled as the catalog, or the write that made them known, spells them |
| `child` | a `relation`, spelled as the `target` of the write, and a `column` |
| `kind` | `copy`, `derive` or `rows`, which the entry of [Answer](../../src/answer/CONCEPT.md) defines |
| `paths` | the routes through steps by which the parent reaches the child; `[]` where none crosses a step, `null` where there are more than 1,000 |

A route is a list of hops from the side of the parent, and never comes back to a column that it left. The hop to the
child is that of the edge itself, and is not listed.

| Field of a hop | What it holds |
|---|---|
| `step` | the index of the step in `steps` |
| `column` | the column of the step; `null` where it has no name, or where the hop reaches the rows of the step |
| `kind` | the kind with which this column is reached |

For `create view t as with a as (select id, flag from s), b as (select id from a where flag) select id from b`:

```json
"steps": [{"kind": "cte", "name": "a", "place": "1:23"}, {"kind": "cte", "name": "b", "place": "1:54"}],
"edges": [{"parent": {"relation": "s", "column": "flag"}, "child": {"relation": "t", "column": "id"}, "kind": "rows",
           "paths": [[{"step": 0, "column": "flag", "kind": "copy"}, {"step": 1, "column": "id", "kind": "rows"}]]},
          {"parent": {"relation": "s", "column": "id"}, "child": {"relation": "t", "column": "id"}, "kind": "copy",
           "paths": [[{"step": 0, "column": "id", "kind": "copy"}, {"step": 1, "column": "id", "kind": "copy"}]]}]
```

### `clauses`

Each clause that holds a use from which an edge of `rows` comes, in the order of their places.

| Field | What it holds |
|---|---|
| `keyword` | the words that open the clause |
| `place`, `end` | those of its first and of its last character; `null` where one is not placed |
| `reads` | the parents of these edges, each once |

A use belongs to the clause whose text holds it:

| The use | Its clause |
|---|---|
| in a subquery | the clause around the subquery |
| a `DISTINCT` | its `SELECT` |
| the condition of a join | its `ON` or `USING` |
| the keys of a natural join | the join |
| the grouping of a pivot, the input of a lateral table function | the `FROM` or the join that holds it |
| the second branch of an `INTERSECT`, an `EXCEPT` or a `MINUS`, and the columns of both branches that it compares | that word |
| the columns of both branches that a `UNION` without `ALL` compares | that word |
| the key of an `ON CONFLICT` | an `ON`, which is not placed |

### `mentions`

The columns that the write names, or takes by their places, of the relations that it reads and of its target.
Without one of them, the write fails or takes another in its stead, whether an edge comes from it or not, as in
`order by a` or `returning a`.

- **Each is a `relation` and a `column`**, spelled as the `parent` of an edge, in the order of relations, then of
  columns.
- **A `*` mentions nothing by itself.** It mentions each of its columns under a list of names, in a branch of a
  `union`, or in an `insert`.
- **An `INSERT` without a column list mentions every column of its target.**

### Gaps

The field `gaps` holds each place where an edge may be missing, ordered by these four fields:

| Field | What it holds |
|---|---|
| `reason` | one of the reasons below |
| `relation` | the relation that the gap concerns, or the table function that an `unattributed_use` names, as the write spells it; or `null` |
| `column` | the output column that it concerns, or a column that the statement names and its target lacks; or `null` |
| `detail` | text for a person, which the contract does not fix |

| Reason | Why an edge may be missing |
|---|---|
| `wildcard` | a `*` stands for columns that are not known |
| `unknown_relation` | the catalog does not know the relation |
| `unresolved_reference` | a name is that of no known column, or may be that of several |
| `unattributed_use` | the reach of a clause cannot be placed, or a function that gives rows is not followed |
| `analysis_failed` | the write holds a form that the tool does not read |

### Refusals

The field `refusal` is `null`, or holds a `reason` and a `detail`, text for a person. The lists of a refused answer
are empty.

| Reason | Why nothing of the write is traced |
|---|---|
| `unparsed` | its `sql` is not one statement under the dialect |
| `not_a_query` | it is neither a query nor a statement that this build reads as a write |
| `other_target` | it is a statement whose own target is not the `target` of the write |
| `invalid` | it is not valid against the catalog, as a column list of another length than the output columns of the query |
| `unnamed_column` | nothing names one of its output columns |
| `duplicate_column` | two of its output columns are named alike |

## What may change within protocol 1

- **A response may gain a field.** A caller ignores a field that it does not know.
- **A gap or a refusal may have a new reason.** A caller reads it as one of no known reason.
- **A write that is refused may come to be read.**
- **The fields of the request and their meanings do not change.**
