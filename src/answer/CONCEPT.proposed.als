-- Answer: the sentences of its entry, each stated so that it can break.

-- What the entry speaks of. Relation and Column are identities, and so is Pair, a parent column with a child column:
-- nothing depends on what they are.
sig Relation {}
sig Column {}
sig Pair {}
abstract sig Kind {}
one sig Copy, Derive, Rows extends Kind {}
sig Gap { about: lone Relation }
-- A write, the relations that it reads and that the catalog does not know when it is read, and the columns that its text
-- names or takes by their places.
sig Write { unknown: set Relation, text: set Column }

-- The first of some kinds, in the order that the entry gives.
fun first[kinds: set Kind]: lone Kind {
  Copy in kinds => Copy else (Derive in kinds => Derive else kinds)
}

-- What is known at one moment: for each write, the kind of the edge that joins a pair, its gaps, and the columns that it
-- mentions; the writes that are refused; and those whose answer is given.
sig State {
  kind: Write -> Pair -> Kind, gaps: Write -> Gap, mentions: Write -> Column, refused: set Write, told: set Write
}

pred give[pre, post: State, w: Write, p: Pair, k: Kind] {
  w not in pre.told
  post.kind = pre.kind - w -> p -> Kind + w -> p -> first[pre.kind[w][p] + k]
  post.gaps = pre.gaps
  post.mentions = pre.mentions
  post.refused = pre.refused
  post.told = pre.told
}
pred mention[pre, post: State, w: Write, c: Column] {
  w not in pre.told
  c in w.text
  post.mentions = pre.mentions + w -> c
  post.kind = pre.kind
  post.gaps = pre.gaps
  post.refused = pre.refused
  post.told = pre.told
}
pred miss[pre, post: State, w: Write, g: Gap] {
  w not in pre.told
  post.gaps = pre.gaps + w -> g
  post.kind = pre.kind
  post.mentions = pre.mentions
  post.refused = pre.refused
  post.told = pre.told
}
pred refuse[pre, post: State, w: Write] {
  w not in pre.told
  post.refused = pre.refused + w
  post.told = pre.told + w
  post.kind = pre.kind - w -> Pair -> Kind
  post.gaps = pre.gaps - w -> Gap
  post.mentions = pre.mentions - w -> Column
}
pred tell[pre, post: State, w: Write] {
  w not in pre.told
  -- each relation that the catalog does not know has its gap by now
  w.unknown in pre.gaps[w].about
  -- and each column that its text names or takes by its place is known to be mentioned
  w.text in pre.mentions[w]
  post.told = pre.told + w
  post.kind = pre.kind
  post.mentions = pre.mentions
  post.gaps = pre.gaps
  post.refused = pre.refused
}
pred step[pre, post: State] {
  (some w: Write, p: Pair, k: Kind | give[pre, post, w, p, k]) or
  (some w: Write, c: Column | mention[pre, post, w, c]) or
  (some w: Write, g: Gap | miss[pre, post, w, g]) or
  (some w: Write | refuse[pre, post, w] or tell[pre, post, w])
}

-- What is true at every moment.
pred sound[s: State] {
  all w: Write, p: Pair | lone s.kind[w][p]
  s.refused in s.told
  all w: s.refused | no s.kind[w] and no s.gaps[w] and no s.mentions[w]
  all w: s.told - s.refused | w.unknown in s.gaps[w].about and w.text = s.mentions[w]
  all w: Write | s.mentions[w] in w.text
}

-- "A write that is refused has no edge and no gap"
assert Sound {
  all pre, post: State | sound[pre] and step[pre, post] implies sound[post]
}
check Sound for 4

-- "An answer tells the edges of one write, and each place where an edge may be missing."
assert NothingHidden {
  all pre, post: State, w: Write | sound[pre] and tell[pre, post, w] implies
    post.kind[w] = pre.kind[w] and post.gaps[w] = pre.gaps[w] and (all r: w.unknown | some g: post.gaps[w] | g.about = r)
}
check NothingHidden for 4

-- "It tells also each column that the write mentions, even one from which no edge comes."
assert EveryMention {
  all pre, mid, post: State, w: Write, c: Column |
    sound[pre] and mention[pre, mid, w, c] and tell[mid, post, w] implies c in post.mentions[w] and post.kind = pre.kind
}
check EveryMention for 4

-- "when several kinds apply, the first of `copy`, `derive`, `rows` is kept"
assert WhateverTheOrder {
  all a, b, c, d, e: State, w: Write, p: Pair, k, l: Kind |
    no a.kind and give[a, b, w, p, k] and give[b, c, w, p, l] and give[a, d, w, p, l] and give[d, e, w, p, k]
      implies c.kind = e.kind
}
check WhateverTheOrder for 4 but 5 State

-- "when several kinds apply, the first of `copy`, `derive`, `rows` is kept"
assert TheFirstOfThem {
  all a, b, c: State, w: Write, p: Pair, k, l: Kind |
    no a.kind and give[a, b, w, p, k] and give[b, c, w, p, l] implies
      one c.kind[w][p] and (c.kind[w][p] = Copy iff Copy in k + l) and (c.kind[w][p] = Rows iff k + l = Rows)
}
check TheFirstOfThem for 4

-- A write whose query is a `*`: the relations that it covers, and the columns that a list gives to the target. What is
-- given for it: for a relation, the edges from its columns to those of the target, both by their names.
sig Name {}
sig Star { over: some Relation, listed: some Name }
sig Given { of: one Star, edges: Relation -> Name -> Name }
pred unfold[g: Given] {
  g.edges = { r: Relation, parent, child: Name | g.of.over = r and child in g.of.listed and parent = child }
}

-- "Where a `*` over one relation alone gives a relation its listed columns, each comes from the column of the same name."
assert FromItsNamesake {
  all g: Given, child: g.of.listed | unfold[g] implies
    (one g.of.over => g.edges.child = g.of.over -> child else no g.edges)
}
check FromItsNamesake for 4

-- What a query takes its rows from: relations, whose columns a list or a write may tell, and functions that the analysis
-- does not follow, whose columns none tells. What the gaps name: the relations that are unknown, and these functions.
sig Function {}
sig Reading { takes: set Relation + Function, known: set Relation, unfound, unfollowed: set Relation + Function }
pred named[r: Reading] {
  r.unfound = (r.takes & Relation) - r.known
  r.unfollowed = r.takes & Function
}

-- "A gap names an unknown relation only where a list or a write could tell its columns."
assert AListCures {
  all pre, post: Reading |
    named[pre] and named[post] and post.takes = pre.takes and post.known = pre.known + (pre.unfound & Relation)
      implies no post.unfound and post.unfollowed = pre.unfollowed
}
check AListCures for 4

-- "Every write has exactly one answer"
assert OneAnswer {
  all pre, post: State, w: pre.told | step[pre, post] implies
    post.kind[w] = pre.kind[w] and post.gaps[w] = pre.gaps[w] and post.mentions[w] = pre.mentions[w]
      and (w in post.refused iff w in pre.refused)
}
check OneAnswer for 4

-- "unknown is not none"
assert UnknownIsNotNone {
  all s: State, w: s.told | sound[s] and no s.gaps[w] and w not in s.refused implies no w.unknown
}
check UnknownIsNotNone for 4

-- "After a write is read against the catalog, whoever asks about it is given one answer."
run Story {
  some disj a, b, c, d, e, f: State, disj v, w: Write, p: Pair, g: Gap, m: Column |
    no a.kind and no a.gaps and no a.mentions and no a.told and sound[a] and give[a, b, v, p, Derive]
      and mention[b, c, v, m] and miss[c, d, v, g] and some v.unknown and tell[d, e, v] and refuse[e, f, w]
} for 4 but 6 State
