# Call it from a program

Run the binary, read JSON on its standard output, and read its status. There are two ways in, and what you hold
decides which one is yours.

```mermaid
%% Drawn by hand
flowchart TD
hold{"What do you hold?"} -->|"files of SQL"| command["a command with --json"]
hold -->|"writes and columns<br/>in memory"| request["a request on standard input"]
command --> walk["one walk, or one list,<br/>over all the files"]
request --> answers["one answer for each write:<br/>edges, clauses, places"]
```

## If you hold files

Add `--json` to a command. This gives every write that names the column, or a column that its value reaches:

```sh
static-sql-lineage uses --dialect duckdb --json lineitem.l_discount examples/tpch \
  | jq -r '.mentions[].writes[]' | sort -u
```

[The command line](../reference/commands.md) gives the fields of each command.

## If you hold writes

Send one request, and read one response:

```mermaid
%% Drawn by hand
sequenceDiagram
participant P as Your program
participant T as static-sql-lineage
P->>T: starts it, without an argument
P->>T: one request in JSON, then the end of standard input
alt the request is read
T-->>P: one response in JSON, status 0
else it is refused as a whole
T-->>P: one line on standard error, status 2
end
Note over T: it has exited, and keeps nothing
```

```sh
cat > request.json <<'JSON'
{"protocol": 1, "dialect": "duckdb",
 "catalog": [{"relation": "raw.orders", "columns": ["id", "amount", "status"]}],
 "writes": [{"id": "orders", "target": "orders",
             "sql": "select id, amount * 100 as cents from raw.orders where status = 'paid'"}]}
JSON
static-sql-lineage < request.json \
  | jq -r '.answers[] | .edges[] | "\(.parent.column) -> \(.child.column): \(.kind)"'
```

It prints:

```text
id -> id: copy
status -> id: rows
amount -> cents: derive
status -> cents: rows
```

[The protocol](../reference/protocol.md) gives each field of the request and of the response.

- **Send all the writes of a project in one request**, in any order: each one gives its columns to those that read
  it.
- **If your program knows the columns of a base table**, put them in `catalog`.

## Before your program says "nothing uses it"

An empty list of edges is not an answer by itself. Check that nothing hides an edge:

- **of a command**, that `gaps`, `refusals`, `not_read` and `replaced_twice` are empty and that `skipped` is 0; and,
  where these fields are there, that `told_apart` and `paths_unknown` are empty, and that `further.hiding` is 0:

  ```sh
  static-sql-lineage uses --dialect duckdb --json lineitem.l_comment examples/tpch \
    | jq '([.gaps, .refusals, .not_read, .replaced_twice, .told_apart, .paths_unknown] | add | length) == 0
             and .skipped == 0 and (.further.hiding // 0) == 0'
  ```

- **of a response**, that the `gaps` of each answer are empty and that its `refusal` is `null`.

## So that a new version does not break it

- **Ignore a field that you do not know**, and read a reason that you do not know as an unknown one: both may come
  within protocol 1.
- **Do not read the text of a command, nor a `detail`**: their words may change.
- **If you want the same answer twice**, send the same files or the same request to the same version. Nothing else,
  no network and no cache, takes part.
