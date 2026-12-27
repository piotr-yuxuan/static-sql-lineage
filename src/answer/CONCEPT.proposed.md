# Answer

## Purpose

Say of one write which columns reach which, and how, and what could not be told, so that whoever is about to rely on a
column, or to change it, never takes what is unknown for nothing.

## Operational principle

After a write is read against the catalog, whoever asks about it is given one answer. An answer tells the edges of one
write, and each place where an edge may be missing. It tells also each column that the write mentions, even one from
which no edge comes. The kind of each edge says whether the value is copied, whether it is computed, or whether the
column only decides which rows there are. A write that is refused has no edge and no gap, and its answer says why, with
nothing of what it mentions. Only where the answer has no gap and no refusal may they say that a column has no upstream:
unknown is not none.

## State

- For each write: its edges, its gaps, each with its reason, and its refusal, if any. Every write has exactly one
  answer, which depends on the write, on the catalog and on the dialect.
- For each edge: its kind, and its paths, the columns of steps through which the parent reaches the child, in order,
  each with the kind of that hop.
- For each write: its output columns, when all are known; for a contribute write, which adds rows to its target, or
  changes or removes some, the target's columns that it reaches.
- For each write: its clauses that hold a use from which a `rows` edge comes, each by its first words, such as `WHERE`,
  with the columns of relations that it reads.
- For each write: the columns that it mentions, of the relations that it reads and of its target.

## Actions

- give (write, parent, child, kind): the write has an edge from the parent to the child. The child is a column of the
  write's target; the parent is a column of a relation that the write reads. A write gives at most one edge per pair of
  columns: when several kinds apply, the first of `copy`, `derive`, `rows` is kept, but a `UNION` that copies in one
  branch and computes in another gives a `derive`, as the word *copy* says. Where a `*` over one relation alone gives a
  relation its listed columns, each comes from the column of the same name. This is for a `*` over a relation that
  nobody describes, and the gap that says so stays. An `INSERT`, or a list of names, takes the columns by their places
  and not by their names, so that the `*` tells none of them there.
- mention (write, column): the write names this column of a relation, wherever the name stands, or takes it by its
  place, so that once the column is dropped the write fails, or takes another in its stead. A `*` alone mentions none.
  But a name that finds its column through the `*` of a step mentions the column that this `*` takes. And where the
  columns that a `*` gives are taken by their places, by the other branch of a set operation, by a comparison, by an
  `INSERT`, by a list of names or by the number of one of them, each is mentioned, up to the last that the list names or
  that the number says. Two branches that take the same columns of the same relation lose them together, so that they
  mention none of them for each other. The column list of an `INSERT`, a `SET` and a condition on the target mention
  columns of the target; an `INSERT` without a list mentions all those that it fills.
- miss (write, reason): an edge of the write may be missing here, and this is a gap.
- refuse (write, reason): the write cannot be read as one, and nothing of it is traced.
- tell (write): the answer is given whole, and does not change any more.

## Words to use

- answer: what the tool says of one write: its edges, its gaps, its refusal, and the columns that it mentions.
- edge: `(parent relation, parent column) -> (child relation, child column)`, with a kind.
- copy: on every row that takes the parent's value, it comes unchanged, perhaps renamed: a column selected or aliased,
  through `*`, CTEs and subqueries, in each branch of a `UNION` that reads it. Where one branch copies a parent and
  another computes from that same parent, the edge is a `derive`.
- derive: the child's value is computed from the parent's: an operator, a cast, any function, `coalesce` and `CASE`
  included, an aggregate, a window function with its partition, order and frame, a path into a semi-structured value.
- rows: the parent column decides which rows the child has, or how they group, and its value does not reach the child:
  `WHERE`, the condition of a join, `GROUP BY` and `DISTINCT` towards the other columns, `HAVING`, `QUALIFY`, an `ORDER
  BY` that decides which rows are kept, under a limit or a `DISTINCT ON`, `IN` and `EXISTS`, the input of a lateral
  table function. A `UNION` without `ALL`, an `INTERSECT` and an `EXCEPT` compare whole rows: there every column of
  both branches decides which rows are kept, as under a `DISTINCT`. Where a query keeps only some of the rows that a
  step gives it in an order, the step's `ORDER BY` counts as one of the query's own, though some products promise no
  such order. Where a `row_number()` whose window has no order numbers these rows, it counts as the window's. Where an
  `INSERT` says what becomes of a row whose key the target has already, as by an `ON CONFLICT`, the columns of that key
  decide which rows come in. So does the order in which its query gives them, by its own `ORDER BY` or by that of a
  step, since it says which of two rows with one key stays. A statement that does not name the key has a gap.
- path: the columns of steps through which an edge's parent reaches its child.
- gap: a place where an edge may be missing, with its reason: a `*` whose columns are unknown; a relation that the
  catalog does not know; a reference that resolves to nothing known; a clause whose reach the analysis cannot place, or
  a function that gives rows and that the analysis does not follow; an analysis that failed. A gap names an unknown
  relation only where a list or a write could tell its columns.
- refusal: the write is not one query or statement that the tool reads, is a statement whose target is not the write's,
  has an output column that nothing names, or two named alike, or is not valid against the catalog, such as an `INSERT`
  whose query gives more or fewer columns than its column list, or than the target where it has no such list. A name
  that the catalog does not know, of a relation or of a column, refuses nothing: it is a gap, where an edge may be
  missing for it.

## Words to avoid

- result: say answer
- report: say answer
- link: say edge
- flow: say edge
- mapping: say edge

## What it is not

A part of its write: the same write read against another catalog has another answer. Not a claim that a column has no
upstream, unless the answer has no gap and no refusal.

An edge is not the dependency of one relation on another as a whole, which holds whether or not a column flows. A step
is never an end; the paths of an edge name the steps between its ends. No edge comes from a column read only by an
`ORDER BY` that decides no more than the order, nor from a literal, `count(*)` or `current_date`, which have no parent
column. The clauses of a contribute write reach the columns that it writes, those of a `WHEN` the columns of its own
action alone, but what the condition of a `DELETE` and the `ON` of a `MERGE` read of other relations reaches every
column of the target. The target's own columns, in a condition of an `UPDATE`, a `DELETE` or a `MERGE`, or in the key
by which an `INSERT` finds a row that is there, give no edge: the key's edges come from the columns that fill it; but
the value that a `SET` gives comes from a column of the target as from any other, as in `set a = a + 1`.

## Done here and nowhere else

Deciding, within one write, which column reaches which and with which kind, and what is told when an edge may be
missing.
