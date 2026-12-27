# How the concepts fit together

The code of static-sql-lineage is laid out by five ideas, and each has one folder. This page shows how a question
goes through them. It is for whoever wants to change the tool, or to know what stands behind an answer.

## Five ideas

```mermaid
%% Drawn by hand
flowchart TD
files["Files of SQL,<br/>or a request"] --> write
write["<b>Write</b><br/>what does this statement fill,<br/>and from what?"] --> answer
catalog["<b>Catalog</b><br/>which columns<br/>has each table?"] --> answer
answer["<b>Answer</b><br/>which column of this write<br/>reaches which, and how?"] --> lineage
answer -->|"the columns that it gives"| catalog
lineage["<b>Lineage</b><br/>where does that lead,<br/>from write to write?"] --> out["The text,<br/>JSON or a drawing"]
dialect["<b>Dialect</b><br/>what does this name mean<br/>in this product?"] -.-> write
dialect -.-> catalog
dialect -.-> answer
```

| Idea | Its question | What it alone decides |
|---|---|---|
| [Dialect](../../src/dialect/CONCEPT.md) | what does this name or this clause mean in this product? | whether two spellings are one name |
| [Write](../../src/write/CONCEPT.md) | what does this statement fill, and from what? | what a script holds, and which write comes before which |
| [Catalog](../../src/catalog/CONCEPT.md) | which columns does this relation have? | what is known of its columns, and when nobody knows |
| [Answer](../../src/answer/CONCEPT.md) | which column of this write reaches which? | the kind of each edge, and what is told where one may be missing |
| [Lineage](../../src/lineage/CONCEPT.md) | where does it lead, from one write to the next? | how the edges of several writes are joined and followed |

Each folder holds an entry, `CONCEPT.md`, which defines the idea in plain words. The owner of the project alone
changes an entry. The code follows it, and [the differences](../reference/differences.md) list where it does not
yet.

## One question, from end to end

Somebody runs `trace orders.revenue sql/`:

```mermaid
%% Drawn by hand
sequenceDiagram
participant C as command
participant W as Write
participant K as Catalog
participant A as Answer
participant L as Lineage
C->>W: here are the files
W->>K: these CREATE TABLE give columns
W->>C: these are the writes, in their order
loop each write that the walk may need, in this order
C->>A: this write, with what the catalog knows
A->>K: these are its output columns
A->>L: these are its edges and its gaps
end
C->>L: go upstream from orders.revenue
L->>C: the edges met, and what may hide one
```

The order matters in the loop. A view that reads `select * from stg_orders` can be answered only once `stg_orders`
has been, since its columns come from there. This is why the tool works out the order of the writes before it looks
at a single column.

## Why no idea knows another

No folder of a concept imports that of another. In the drawing above, no arrow is a call from one to the next: the
code that carries a write to Answer, or a column to Catalog, stands in `src/syncs/`, one file for each tie.

- **An idea can be read alone.** Whoever wants to know when a relation is unknown opens Catalog, and nothing there
  speaks of edges.
- **A rule has one place.** Whether `[Orders]` and `orders` are one name is decided in Dialect. Were Answer to
  compare names by itself, the two would one day disagree on a dialect, and an edge would be lost without a word.
- **The price is one more file to open** when one follows a question from end to end, as above.

`src/shared/` holds what all of them use and what decides nothing: names, lists, texts. A check, `four-loops check`,
fails where one folder imports another.

## The parser is a guest

[polyglot-sql](https://crates.io/crates/polyglot-sql) turns text into a tree. The tool does not ask it for lineage:
it is our own walk over the tree that says which column reaches which.

- **`src/engine/` gives it every text to parse**, and holds what the concepts share of its tree. Write, Answer and
  Dialect also read the types of that tree.
- **Its faults stay in one file.** Where it reads a form wrongly, `src/engine/workaround.rs` mends the reading if
  that can be done exactly. Otherwise the answer keeps a gap or a refusal, but for [the faults that pass in
  silence](../reference/differences.md#in-silence). `tests/engine.rs` lists each fault, and a row that begins to
  pass tells that a workaround may go.

## Where to go from here

- **To change what the tool means**, read the entry of the idea first, then [`AGENTS.md`](../../AGENTS.md), which
  says how a change is proposed.
- **To find a function that exists already**, look at [the lists of operations](../reference/concepts.md).
- **To know why something was decided**, read [the decisions](../decisions.md).
