# Edge

## Purpose

Say, within one write, which column reaches which, and how, so that a value that is only copied is told from one that is
computed, and from a column that only decides which rows there are.

## Operational principle

After a write is traced, each column of its target has an edge from every column that reaches it, and the kind of the
edge says whether the value is copied, whether it is computed, or whether the parent only decides the rows. A write
gives at most one edge per pair of columns; when several kinds apply, the first of `copy`, `derive`, `rows` is kept.

## State

- For each write, and each pair of a parent column and a child column that it joins: the kind of the edge.
- For each edge: its paths, the columns of steps through which the parent reaches the child, in order, each with the
  kind of that hop.

## Actions

- give (write, parent, child, kind): the write has an edge from the parent to the child. The child is a column of the
  write's target; the parent is a column of a relation that the write reads.

## Words to use

- edge: `(parent relation, parent column) -> (child relation, child column)`, with a kind.
- copy: on every row, the child's value is the parent's, unchanged, perhaps renamed: a column selected or aliased,
  through `*`, CTEs and subqueries, in each branch of a `UNION`.
- derive: the child's value is computed from the parent's: an operator, a cast, any function, `coalesce` and `CASE`
  included, an aggregate, a window function with its partition, order and frame, a path into a semi-structured value.
- rows: the parent column decides which rows the child has, or how they group, and its value does not reach the child:
  `WHERE`, the condition of a join, `GROUP BY` and `DISTINCT` towards the other columns, `HAVING`, `QUALIFY`, `ORDER
  BY` under a limit, `IN` and `EXISTS`, the input of a lateral table function.
- path: the columns of steps through which an edge's parent reaches its child.

## Words to avoid

- link: say edge
- flow: say edge
- mapping: say edge

## What it is not

The dependency of one relation on another as a whole, which holds whether or not a column flows. A step is never an
end; the paths of an edge name the steps between its ends. No edge comes from a column read only by `ORDER BY` without
a limit, nor from a literal, `count(*)` or `current_date`, which have no parent column. The clauses of a contribute
write reach the columns that it writes, but the condition of a `DELETE` and the `ON` of a `MERGE` reach every column of
the target; a condition on the target's own row in `UPDATE`, `DELETE` or `MERGE` gives no edge.

## Done here and nowhere else

Deciding which column reaches which, and with which kind.
