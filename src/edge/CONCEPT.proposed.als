-- Edge: the sentences of its entry, each stated so that it can break.

-- What the entry speaks of. Write and Column are identities: nothing depends on what they are.
sig Write {}
sig Column {}
abstract sig Kind {}
one sig Copy, Derive, Rows extends Kind {}

-- The first of some kinds, in the order that the entry gives.
fun first[kinds: set Kind]: lone Kind {
  Copy in kinds => Copy else (Derive in kinds => Derive else kinds)
}

-- What is known at one moment: the kind of the edge between a parent and a child, in one write.
sig State { kind: Write -> Column -> Column -> Kind }

pred give[pre, post: State, w: Write, parent, child: Column, k: Kind] {
  post.kind = pre.kind - w -> parent -> child -> Kind
    + w -> parent -> child -> first[pre.kind[w][parent][child] + k]
}
pred step[pre, post: State] {
  some w: Write, parent, child: Column, k: Kind | give[pre, post, w, parent, child, k]
}

-- What is true at every moment.
pred sound[s: State] { all w: Write, parent, child: Column | lone s.kind[w][parent][child] }

-- "A write gives at most one edge per pair of columns"
assert OneEdgeAPair {
  all pre, post: State | sound[pre] and step[pre, post] implies sound[post]
}
check OneEdgeAPair for 4

-- "when several kinds apply, the first of `copy`, `derive`, `rows` is kept"
assert WhateverTheOrder {
  all a, b, c, d, e: State, w: Write, parent, child: Column, k, l: Kind |
    no a.kind and give[a, b, w, parent, child, k] and give[b, c, w, parent, child, l]
      and give[a, d, w, parent, child, l] and give[d, e, w, parent, child, k]
      implies c.kind = e.kind
}
check WhateverTheOrder for 4 but 5 State

-- "After a write is traced, each column of its target has an edge from every column that reaches it"
assert NoneIsLost {
  all a, b, c: State, w: Write, parent, child: Column, k: Kind |
    give[a, b, w, parent, child, k] and step[b, c] implies some c.kind[w][parent][child]
}
check NoneIsLost for 4

-- "After a write is traced, each column of its target has an edge from every column that reaches it"
run Story {
  some disj a, b, c: State, w: Write, disj p, q, child: Column |
    no a.kind and give[a, b, w, p, child, Copy] and give[b, c, w, q, child, Rows]
} for 4
