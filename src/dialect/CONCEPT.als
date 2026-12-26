-- Dialect: the sentences of its entry, each stated so that it can break.

-- What the entry speaks of. A text is an identity. A dialect gives each spelling, once it is completed, the form that it
-- takes when it is normalized.
sig Text {}
sig Spelling {}
sig Dialect { normal: Spelling -> one Text }
sig Request {}

-- What is known at one moment: the dialects of the build, the dialect under which each request is read, and the requests
-- that are refused.
sig State { built: set Dialect, under: Request -> Dialect, refused: set Request }

pred name[pre, post: State, q: Request, d: Dialect] {
  q not in pre.under.Dialect + pre.refused
  post.built = pre.built
  d in pre.built
    => (post.under = pre.under + q -> d and post.refused = pre.refused)
    else (post.under = pre.under and post.refused = pre.refused + q)
}
pred step[pre, post: State] { some q: Request, d: Dialect | name[pre, post, q, d] }

-- The spellings that are one name in a request.
fun alike[s: State, q: Request]: Spelling -> Spelling {
  { x, y: Spelling | some d: s.under[q] | d.normal[x] = d.normal[y] }
}

-- What is true at every moment.
pred sound[s: State] {
  s.under in Request -> s.built
  no s.refused & s.under.Dialect
  all q: Request | lone s.under[q]
}

-- "is refused as a whole, and never read as generic SQL"
assert NeverGeneric {
  all pre, post: State, q: Request, d: Dialect | sound[pre] and name[pre, post, q, d] implies
    sound[post] and (d not in pre.built implies q in post.refused)
}
check NeverGeneric for 4

-- "The dialect decides whether two spellings name one relation, or one column of it."
assert OneNameThroughout {
  all a, b, c: State, q: Request, d: Dialect | name[a, b, q, d] and d in a.built and step[b, c] implies
    c.under[q] = d and alike[c, q] = { x, y: Spelling | d.normal[x] = d.normal[y] }
}
check OneNameThroughout for 4

-- "After a request names its dialect, every name and every write of the request is read under that dialect's grammar"
run Story {
  some disj a, b, c: State, disj q, r: Request, disj d, e: Dialect, disj x, y: Spelling |
    no a.under and no a.refused and sound[a] and name[a, b, q, d] and name[b, c, r, e]
      and x -> y in alike[c, q] and x -> y not in alike[c, r] and some c.under[r]
} for 4
