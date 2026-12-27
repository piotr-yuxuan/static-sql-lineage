-- Lineage: the sentences of its entry, each stated so that it can break.

-- What the entry speaks of. Column and Write are identities: nothing depends on what they are.
sig Relation {}
sig Column { of: one Relation }
-- What a write reads holds what it may read, so that a write which reads what nobody can name reads every relation.
sig Write { reads: set Relation, fills: one Relation }
abstract sig Kind {}
one sig Copy, Derive, Rows extends Kind {}

-- The first of some kinds, in the order that the entry gives.
fun first[kinds: set Kind]: lone Kind {
  Copy in kinds => Copy else (Derive in kinds => Derive else kinds)
}

-- What is known at one moment: for a parent and a child, the kind that is kept and the writes that give the pair; and the
-- columns that each write mentions.
sig State { kind: Column -> Column -> Kind, by: Column -> Column -> Write, mentions: Write -> Column }

pred join[pre, post: State, w: Write, parent, child: Column, k: Kind] {
  post.kind = pre.kind - parent -> child -> Kind + parent -> child -> first[pre.kind[parent][child] + k]
  post.by = pre.by + parent -> child -> w
  post.mentions = pre.mentions
}
pred mention[pre, post: State, w: Write, c: Column] {
  post.mentions = pre.mentions + w -> c
  post.kind = pre.kind
  post.by = pre.by
}

-- One walk at one moment: from which column, in which direction, and the columns met so far.
abstract sig Way {}
one sig Upstream, Downstream extends Way {}
sig Walk { from: one Column, way: one Way, met: set Column }

-- From a column to those that lie one edge further, in a direction.
fun further[s: State, w: Way]: Column -> Column {
  { a, b: Column | (w = Upstream and some s.kind[b][a]) or (w = Downstream and some s.kind[a][b]) }
}
-- Whether the walk can go on, from a column that it has met to one that it has not.
pred open_way[w: Walk, s: State, a, b: Column] {
  a in w.met and b not in w.met
  a -> b in further[s, w.way]
}
pred follow[pre, post: Walk, s: State, a, b: Column] {
  open_way[pre, s, a, b]
  post.met = pre.met + b
  post.from = pre.from
  post.way = pre.way
}

-- "the first of `copy`, `derive`, `rows` is kept, with every one of those writes"
assert WhicheverWriteIsFirst {
  all a, b, c, d, e: State, v, w: Write, parent, child: Column, k, l: Kind |
    no a.kind and no a.by and join[a, b, v, parent, child, k] and join[b, c, w, parent, child, l]
      and join[a, d, w, parent, child, l] and join[d, e, v, parent, child, k]
      implies c.kind = e.kind and c.by[parent][child] = v + w and one c.kind[parent][child]
        and (c.kind[parent][child] = Copy iff Copy in k + l) and (c.kind[parent][child] = Rows iff k + l = Rows)
}
check WhicheverWriteIsFirst for 4 but 5 State

-- "A column is followed back to the columns that no write fills, or on to the last ones that it reaches."
assert ToTheEnd {
  all s: State, w: Walk |
    w.from in w.met and (no a, b: Column | open_way[w, s, a, b]) implies
      (w.way = Upstream => (all b: w.met, a: Column | some s.kind[a][b] implies a in w.met)
        else (all a: w.met, b: Column | some s.kind[a][b] implies b in w.met))
}
check ToTheEnd for 4

-- "Where several writes fill one relation, each of them is followed."
assert EachWriteIsFollowed {
  all a, b, c: State, v, w: Write, p, q, child: Column, k, l: Kind, t: Walk |
    join[a, b, v, p, child, k] and join[b, c, w, q, child, l] and t.way = Upstream and child in t.met
      and (no x, y: Column | open_way[t, c, x, y]) implies p + q in t.met
}
check EachWriteIsFollowed for 4

-- What may hide an edge, and what a walk tells of it at its end: a gap or a refusal, with its write and, for a gap on
-- one column, that column; or a statement that was not read, which has neither.
sig Hidden { at: lone Write, on: lone Column }
sig Known { hidden: set Hidden }
sig Told { walk: one Walk, tells: set Hidden }
pred hide[pre, post: Known, h: Hidden] { post.hidden = pre.hidden + h }
pred end[t: Told, s: State, k: Known] {
  no a, b: Column | open_way[t.walk, s, a, b]
  t.walk.way = Downstream implies t.tells = { h: k.hidden | no h.at or some h.at.reads & t.walk.met.of }
  t.walk.way = Upstream implies t.tells =
    { h: k.hidden | no h.at or (some h.at.fills & t.walk.met.of and h.on in t.walk.met) }
}

-- "What was not read is told with every walk, so that an empty one is not taken for a column that nothing uses."
assert EmptyIsNotUnused {
  all pre, post: Known, h: Hidden, s: State, t: Told |
    no h.at and hide[pre, post, h] and end[t, s, post] implies h in t.tells
}
check EmptyIsNotUnused for 4

-- "What a column reaches is told with every gap of the writes that read a relation on the way"
assert EveryGapOnTheWay {
  all pre, post: Known, h: Hidden, s: State, t: Told, c: t.walk.met |
    hide[pre, post, h] and end[t, s, post] and t.walk.way = Downstream and c.of in h.at.reads implies h in t.tells
}
check EveryGapOnTheWay for 4

-- "`trace` tells the refusal of each write that fills one, and its gaps on the whole write or on a column that was met."
assert ItsOwnGapsAlone {
  all pre, post: Known, h: Hidden, s: State, t: Told, c: t.walk.met |
    hide[pre, post, h] and end[t, s, post] and t.walk.way = Upstream and h.at.fills = c.of implies
      (no h.on implies h in t.tells) and (h.on = c implies h in t.tells)
        and (some h.on and h.on not in t.walk.met implies h not in t.tells)
}
check ItsOwnGapsAlone for 4

-- The columns that the value of a column reaches, itself among them: by edges that carry it, `copy` and `derive`.
fun carried[s: State, c: Column]: set Column {
  c.*({ a, b: Column | some s.kind[a][b] - Rows })
}
-- The writes that `uses` tells for a mention.
fun mentioning[s: State, w: Walk]: set Write { { v: Write | some s.mentions[v] & carried[s, w.from] } }

-- "even where no edge leads further"
assert MentionedWithoutAnEdge {
  all pre, post: State, v: Write, w: Walk |
    mention[pre, post, v, w.from] and (no c: Column | some post.kind[w.from][c]) implies v in mentioning[post, w]
}
check MentionedWithoutAnEdge for 4

-- "or a column that this one's value reaches, by `copy` and `derive` edges alone"
assert NotForItsRowsAlone {
  all s: State, v: Write, w: Walk |
    (no c: Column | some s.kind[w.from][c] - Rows) and w.from not in s.mentions[v] implies v not in mentioning[s, w]
}
check NotForItsRowsAlone for 4

-- The relations that writes fill and that no other write reads; and what is told as unused, where nothing is hidden.
fun final: set Relation { { r: Write.fills | no w: Write | r in w.reads and w.fills != r } }
pred unused[s: State, c: Column] {
  c.of in Write.fills - final
  no d: c.^({ a, b: Column | some s.kind[a][b] }) | d.of in final
}

-- "a column is told as unused where no way along the edges leads from it to a column of a final one"
assert OnlyToTheUnused {
  all s: State, c, d: Column |
    unused[s, c] and some s.kind[c][d] and d.of in Write.fills implies unused[s, d]
}
check OnlyToTheUnused for 4

-- "Follow a column back to where it comes from, or on to what it reaches"
assert NothingElse {
  all s: State, pre, post: Walk, a, b: Column |
    follow[pre, post, s, a, b] implies
      (all c: post.met - pre.met | some d: pre.met |
        some (pre.way = Upstream => s.kind[c][d] else s.kind[d][c]))
}
check NothingElse for 4

-- "After writes are given, from one project or from several, somebody names a column."
run Story {
  some disj a, b, c: State, disj v, w: Write, disj x, y, z: Column, disj p, q, r: Walk |
    no a.kind and no a.by and join[a, b, v, x, y, Copy] and join[b, c, w, y, z, Derive]
      and p.from = z and p.met = z and p.way = Upstream and follow[p, q, c, z, y] and follow[q, r, c, y, x]
} for 4
