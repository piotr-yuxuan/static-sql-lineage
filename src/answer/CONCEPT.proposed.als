-- Answer: the sentences of its entry, each stated so that it can break.

-- What the entry speaks of. Relation is an identity, and of an edge the answer needs to know its write alone.
sig Relation {}
sig Edge { within: one Write }
sig Write { reads: some Relation }
-- What the catalog knows when a write is read.
sig Catalog { known: set Relation }
-- What the analysis of a write finds beside the relations that the catalog does not know.
sig Finding { found: set Edge, missing: set Gap }
sig Gap { of: lone Relation }

-- What has been told at one moment.
sig State { edges: Write -> Edge, gaps: Write -> Gap, refused: set Write, answered: set Write }

pred trace[pre, post: State, w: Write, k: Catalog, f: Finding] {
  w not in pre.answered
  -- each relation that the catalog does not know is a gap
  w.reads - k.known in f.missing.of
  f.found.within in w
  post.answered = pre.answered + w
  post.edges = pre.edges + w -> f.found
  post.gaps = pre.gaps + w -> f.missing
  post.refused = pre.refused
}
pred refuse[pre, post: State, w: Write] {
  w not in pre.answered
  post.answered = pre.answered + w
  post.refused = pre.refused + w
  post.edges = pre.edges
  post.gaps = pre.gaps
}
pred step[pre, post: State] {
  (some w: Write, k: Catalog, f: Finding | trace[pre, post, w, k, f]) or
  (some w: Write | refuse[pre, post, w])
}

-- What is true at every moment.
pred sound[s: State] {
  s.refused in s.answered
  s.edges.Edge + s.gaps.Gap in s.answered - s.refused
}

-- "or else why nothing of it is traced"
assert NothingOfARefusedWrite {
  all pre, post: State | sound[pre] and step[pre, post] implies sound[post]
}
check NothingOfARefusedWrite for 4

-- "An edge joins two columns, and an answer holds the edges of one write."
assert EdgesOfItsWrite {
  all pre, post: State |
    (all w: Write | pre.edges[w].within in w) and step[pre, post] implies (all w: Write | post.edges[w].within in w)
}
check EdgesOfItsWrite for 4

-- "Every write has exactly one answer"
assert OneAnswer {
  all pre, post: State, w: pre.answered | step[pre, post] implies
    post.edges[w] = pre.edges[w] and post.gaps[w] = pre.gaps[w] and (w in post.refused iff w in pre.refused)
}
check OneAnswer for 4

-- "unknown is not none"
assert UnknownIsNotNone {
  all pre, post: State, w: Write, k: Catalog, f: Finding |
    trace[pre, post, w, k, f] and some w.reads - k.known implies some post.gaps[w]
}
check UnknownIsNotNone for 4

-- "whoever asks is told its edges, and each place where an edge may be missing with its reason, or else why nothing of it is traced"
run Story {
  some disj a, b, c: State, disj v, w: Write, k: Catalog, f: Finding |
    no a.answered and sound[a] and trace[a, b, v, k, f] and some f.found and some f.missing and refuse[b, c, w]
} for 4
