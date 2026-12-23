-- Write: the sentences of its entry, each stated so that it can break.

-- What the entry speaks of. Relation, Column and Row are identities: nothing depends on what they are.
sig Relation {}
sig Column {}
sig Row {}
abstract sig Mode {}
one sig Replace, Contribute extends Mode {}
-- The rows and the output columns of its query, or the rows that its target is left with.
sig Write { target: one Relation, mode: one Mode, outputs: some Column, gives: set Row }

-- What the warehouse holds at one moment, as far as a write changes it.
sig State { rows: Relation -> Row, columns: Relation -> Column }

pred replace[pre, post: State, w: Write] {
  w.mode = Replace
  post.rows = pre.rows - w.target -> Row + w.target -> w.gives
  post.columns = pre.columns - w.target -> Column + w.target -> w.outputs
}
pred contribute[pre, post: State, w: Write] {
  w.mode = Contribute
  post.rows - w.target -> Row = pre.rows - w.target -> Row
  post.columns = pre.columns
}
-- Any action of the concept.
pred step[pre, post: State] {
  (some w: Write | replace[pre, post, w]) or
  (some w: Write | contribute[pre, post, w])
}

-- "a contribute write adds rows to a target that may have other writes, or changes values in it, and leaves its columns as they are"
assert ColumnsStay {
  all a, b, c: State, v, w: Write |
    replace[a, b, v] and contribute[b, c, w] implies c.columns[v.target] = v.outputs
}
check ColumnsStay for 4

-- "a replace write makes its target exactly the query's rows"
assert NothingOfBefore {
  all a, b, c, d: State, w: Write |
    replace[a, b, w] and replace[c, d, w] implies
      b.rows[w.target] = d.rows[w.target] and b.columns[w.target] = d.columns[w.target]
}
check NothingOfBefore for 4

-- "each statement that puts rows into one relation, its target, from a query over relations is a write"
assert OneTarget {
  all a, b: State, w: Write, r: Relation - w.target |
    (replace[a, b, w] or contribute[a, b, w]) implies b.rows[r] = a.rows[r] and b.columns[r] = a.columns[r]
}
check OneTarget for 4

-- "After SQL is read, each statement that puts rows into one relation, its target, from a query over relations is a write with an identity of its own"
run Story {
  some disj a, b, c: State, disj v, w: Write |
    no a.columns and replace[a, b, v] and contribute[b, c, w] and v.target = w.target and b.rows != c.rows
} for 4
