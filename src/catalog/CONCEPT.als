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
-- A statement that lists the columns of a relation.
sig List { relation: one Relation, listed: some Column }

-- What has been given at one moment.
sig State { lists: set List, writes: set Write }

pred declare[pre, post: State, l: List] {
  post.lists = pre.lists + l
  post.writes = pre.writes
}
pred record[pre, post: State, w: Write] {
  post.writes = pre.writes + w
  post.lists = pre.lists
}

-- The writes that define a relation, and the statements that list its columns.
fun defining[s: State, r: Relation]: set Write { { w: s.writes | w.mode = Replace and w.target = r } }
fun listing[s: State, r: Relation]: set List { { l: s.lists | l.relation = r } }

-- The columns of a relation that is known. A relation has a column, so that none says that it is unknown.
fun columns[s: State, r: Relation]: set Column {
  (some defining[s, r] and defining[s, r].ending = Traced)
    => ((all v, w: defining[s, r] | v.outputs = w.outputs) => defining[s, r].outputs else none)
    else ((all k, l: listing[s, r] | k.listed = l.listed) => listing[s, r].listed else none)
}

-- "A contribute write, refused or not, leaves its target as it was, even one that does not parse."
assert ContributeLeavesItsTarget {
  all pre, post: State, w: Write |
    record[pre, post, w] and w.mode = Contribute implies columns[post, w.target] = columns[pre, w.target]
}
check ContributeLeavesItsTarget for 4

-- "whatever the order in which the files give them, the catalog says of each relation which columns it has"
assert TwoWritesInEitherOrder {
  all a, b, c, d, e: State, v, w: Write, r: Relation |
    record[a, b, v] and record[b, c, w] and record[a, d, w] and record[d, e, v] implies columns[c, r] = columns[e, r]
}
check TwoWritesInEitherOrder for 3 but 5 State, 0 List

-- "whatever the order in which the files give them, the catalog says of each relation which columns it has"
assert AListAndAWriteInEitherOrder {
  all a, b, c, d, e: State, l: List, w: Write, r: Relation |
    declare[a, b, l] and record[b, c, w] and record[a, d, w] and declare[d, e, l] implies columns[c, r] = columns[e, r]
}
check AListAndAWriteInEitherOrder for 2 but 5 State

-- "whatever the order in which the files give them, the catalog says of each relation which columns it has"
assert TwoListsInEitherOrder {
  all a, b, c, d, e: State, k, l: List, r: Relation |
    declare[a, b, k] and declare[b, c, l] and declare[a, d, l] and declare[d, e, k] implies columns[c, r] = columns[e, r]
}
check TwoListsInEitherOrder for 3 but 5 State, 0 Write

-- "One that is refused, that does not parse, or whose `*` leaves its output columns unknown, cannot tell them: its target is then unknown, whatever another write says of it, unless a list gives them."
assert NothingStale {
  all pre, post: State, w: Write |
    record[pre, post, w] and w.mode = Replace and w.ending != Traced and w.target not in post.lists.relation
      implies no columns[post, w.target]
}
check NothingStale for 4

-- "Where two of those that count differ, nobody knows which columns the relation has."
assert NeverOneOfTwo {
  all a, b, c: State, v, w: Write |
    record[a, b, v] and record[b, c, w] and v.mode + w.mode = Replace and v.ending + w.ending = Traced and v.target = w.target
      and v.outputs != w.outputs and no defining[a, w.target] implies no columns[c, w.target]
  all a, b, c: State, k, l: List |
    declare[a, b, k] and declare[b, c, l] and k.relation = l.relation and k.listed != l.listed
      and no defining[a, l.relation] implies no columns[c, l.relation]
}
check NeverOneOfTwo for 4

-- "The lists count as soon as one of these queries cannot tell the columns."
assert TheListCounts {
  all a, b, c: State, l: List, w: Write |
    no a.lists and declare[a, b, l] and record[b, c, w] and w.target = l.relation and w.mode = Replace
      and w.ending != Traced implies columns[c, l.relation] = l.listed
}
check TheListCounts for 4

-- "those that the queries of its replace writes give, or else those of its lists"
assert AsItsQuerySays {
  all pre, post: State, w: Write |
    record[pre, post, w] and w.mode = Replace and w.ending = Traced and no defining[pre, w.target]
      implies columns[post, w.target] = w.outputs
  all a, b: State, l: List | declare[a, b, l] and no listing[a, l.relation] and no defining[a, l.relation]
    implies columns[b, l.relation] = l.listed
}
check AsItsQuerySays for 4

-- "After relations are declared with their columns, and others are defined by writes"
run Story {
  some disj a, b, c, d: State, l: List, disj v, x: Write |
    no a.lists and no a.writes and declare[a, b, l] and record[b, c, v] and v.mode = Replace and v.ending = Traced
      and v.target != l.relation and record[c, d, x] and x.mode = Contribute and x.target = l.relation
      and some columns[d, l.relation] and some columns[d, v.target]
} for 4
