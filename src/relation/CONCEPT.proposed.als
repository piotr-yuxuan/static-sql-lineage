-- Relation: the sentences of its entry, each stated so that it can break.

-- What the entry speaks of. A text is an identity, and of a dialect the relation needs to know one thing alone: the form
-- that a spelling takes once it is normalized.
sig Text {}
sig Spelling {}
sig Dialect { normal: Spelling -> one Text }
sig Relation {}

-- What is known at one moment: the dialect of the request, and the spelling that made each relation known.
sig State { dialect: one Dialect, shown: Relation -> Spelling }

-- The form under which each relation is known.
fun form[s: State]: Relation -> Text { s.shown.(s.dialect.normal) }

-- A spelling names the relation that is known under its form, or else makes a new one known.
pred read[pre, post: State, s: Spelling, r: Relation] {
  post.dialect = pre.dialect
  let t = pre.dialect.normal[s] | some form[pre].t
    => (r in form[pre].t and post.shown = pre.shown)
    else (no pre.shown[r] and post.shown = pre.shown + r -> s)
}
pred step[pre, post: State] { some s: Spelling, r: Relation | read[pre, post, s, r] }

-- What is true at every moment: one spelling shows a relation, and no two relations have one form.
pred sound[s: State] {
  all r: Relation | lone s.shown[r]
  all t: Text | lone form[s].t
}

-- "For each relation: its name"
assert OneNameEach {
  all pre, post: State | sound[pre] and step[pre, post] implies sound[post]
}
check OneNameEach for 4

-- "A relation is one under any of its spellings, by the rules that the dialect gives."
assert OneUnderAnySpelling {
  all a, b, c: State, s, t: Spelling, r, q: Relation |
    sound[a] and read[a, b, s, r] and read[b, c, t, q]
      implies (r = q iff a.dialect.normal[s] = a.dialect.normal[t])
}
check OneUnderAnySpelling for 4

-- "spelled as the catalog or the write that made it known does"
assert ShownAsMadeKnown {
  all a, b: State, r: Relation | step[a, b] and some a.shown[r] implies b.shown[r] = a.shown[r]
}
check ShownAsMadeKnown for 4

-- "After a relation is made known under one spelling, and a query names it under another that normalizes alike"
run Story {
  some disj a, b, c: State, disj s, t, u: Spelling, disj r, q: Relation |
    no a.shown and read[a, b, s, r] and read[b, c, u, q] and a.dialect.normal[s] = a.dialect.normal[t] and read[c, c, t, r]
} for 4
