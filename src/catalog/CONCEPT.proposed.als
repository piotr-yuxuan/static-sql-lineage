-- Catalog: the sentences of its entry, each stated so that it can break.

-- What the entry speaks of. Relation and Column are identities: nothing depends on what they are.
sig Relation {}
sig Column {}
abstract sig Mode {}
one sig Replace, Contribute extends Mode {}
-- How the reading of a write ends: traced, with a `*` that leaves its output columns unknown, refused although it
-- parses, or refused because it does not parse.
abstract sig Ending {}
one sig Traced, StarUnknown, Refused, Unparsed extends Ending {}
sig Write { target: one Relation, mode: one Mode, outputs: some Column, ending: one Ending }

-- What is known at one moment. A relation that is known has a column, so that no column says that it is unknown.
sig State { columns: Relation -> Column }

pred declare[pre, post: State, r: Relation, w: Write] {
  post.columns = pre.columns - r -> Column + r -> w.outputs
}
-- Whether a write makes its target unknown.
pred unknown[w: Write] {
  (w.mode = Replace and w.ending in Refused + StarUnknown) or w.ending = Unparsed
}
pred record[pre, post: State, w: Write] {
  unknown[w] implies post.columns = pre.columns - w.target -> Column
  (not unknown[w] and w.mode = Replace) implies post.columns = pre.columns - w.target -> Column + w.target -> w.outputs
  (not unknown[w] and w.mode = Contribute) implies post.columns = pre.columns
}
pred step[pre, post: State] {
  (some r: Relation, w: Write | declare[pre, post, r, w]) or
  (some w: Write | record[pre, post, w])
}

-- "a contribute write, refused or not, leaves its target as it was"
assert ContributeLeavesItsTarget {
  all pre, post: State, w: Write |
    record[pre, post, w] and w.mode = Contribute implies post.columns[w.target] = pre.columns[w.target]
}
check ContributeLeavesItsTarget for 4

-- "a refused replace write, one that does not parse, or one whose `*` leaves its output columns unknown, makes its target unknown"
assert NothingStale {
  all pre, post: State, w: Write |
    record[pre, post, w] and w.mode = Replace and w.ending != Traced implies no post.columns[w.target]
}
check NothingStale for 4

-- "a replace write sets its target's columns to its output columns"
assert FoundByTheNext {
  all a, b, c: State, v, w: Write |
    record[a, b, v] and v.mode = Replace and v.ending = Traced and record[b, c, w] and w.target != v.target
      implies c.columns[v.target] = v.outputs
}
check FoundByTheNext for 4

-- "After relations are declared with their columns, each write is read against the catalog as it stands just before that write"
run Story {
  some disj a, b, c, d: State, w: Write, disj v, x: Write, r: Relation |
    no a.columns and declare[a, b, r, w] and record[b, c, v] and v.mode = Replace and v.ending = Traced
      and v.target != r and record[c, d, x] and x.mode = Replace and x.ending = Refused and x.target = r
} for 4
