-- Write: the sentences of its entry, each stated so that it can break.

-- What the entry speaks of. Relation, Column and Row are identities: nothing depends on what they are.
sig Relation {}
sig Column {}
sig Row {}
abstract sig Mode {}
one sig Replace, Contribute extends Mode {}
-- What its query reads, the output columns of its query, and the rows that it gives.
sig Write { target: one Relation, mode: one Mode, reads: some Relation, outputs: some Column, gives: set Row }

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
      b.rows[w.target] = w.gives and d.rows[w.target] = w.gives and b.columns[w.target] = w.outputs
}
check NothingOfBefore for 4

-- "each statement that puts rows into one relation, its target, from a query over relations is a write"
assert OneTarget {
  all a, b: State, w: Write, r: Relation - w.target |
    (replace[a, b, w] or contribute[a, b, w]) implies b.rows[r] = a.rows[r] and b.columns[r] = a.columns[r]
}
check OneTarget for 4

-- The writes that have been told at one moment, while they are put in order.
sig Telling { told: set Write }

-- The writes that a write must come after: those of each relation that it reads, other than its own target, and for a
-- contribute write, those that define its target.
fun needs: Write -> Write {
  { w, v: Write | v != w and (v.target in w.reads - w.target or (definer[v, w] and w.mode = Contribute)) }
}
pred definer[v, w: Write] { v.mode = Replace and v.target = w.target }
-- Two writes that read each other, through others or not.
pred cycle[v, w: Write] { v in w.^needs and w in v.^needs }

-- A write can be told once those that it must come after are told, but for those of its own cycle.
pred ready[t: Telling, w: Write] {
  w not in t.told
  all v: w.needs - t.told | cycle[v, w]
}
pred tell[pre, post: Telling, w: Write] {
  ready[pre, w]
  post.told = pre.told + w
}

-- What is true at every moment of the telling.
pred ordered[t: Telling] { all w: t.told, v: w.needs | v in t.told or cycle[v, w] }

-- "Each write comes after the writes of what it reads."
assert AfterWhatItReads {
  all pre, post: Telling, w: Write | ordered[pre] and tell[pre, post, w] implies
    ordered[post] and (all v: Write - w | v.target in w.reads - w.target implies v in post.told or cycle[v, w])
}
check AfterWhatItReads for 4

-- "A contribute write comes after those that define its target."
assert AfterItsDefinition {
  all pre, post: Telling, v, w: Write |
    ordered[pre] and tell[pre, post, w] and v.target = w.target and v.mode = Replace and w.mode = Contribute
      implies v in post.told or cycle[v, w]
}
check AfterItsDefinition for 4

-- "Writes that read each other are a cycle"
assert NoneIsLeft {
  all t: Telling | some Write - t.told implies some w: Write | ready[t, w]
}
check NoneIsLeft for 4

-- "Writes that read each other are a cycle"
run Cycle {
  some disj a, b, c: Telling, disj v, w: Write | no a.told and cycle[v, w] and tell[a, b, v] and tell[b, c, w]
} for 4

-- What becomes of a statement of a script: it is a write, it is of use to the writes after it, as a declaration or a
-- `USE` is, or it was not read.
abstract sig Sort {}
one sig AWrite, OfUse, Skipped, Unparsed, Dynamic extends Sort {}
sig Statement { sort: one Sort, defines: lone Relation, fills: lone Relation }
-- A statement that parses and fills a relation is a write, whether it defines the relation or not; one that only defines
-- its relation is of use, as a list of columns is.
fact Sorts { all s: Statement | s.sort not in Unparsed + Dynamic implies (s.sort = AWrite iff some s.fills) }
-- What has been made of a script at one moment.
sig Reading { found: set Statement, used: set Statement, unread: set Statement }

pred find[pre, post: Reading, s: Statement] {
  s not in pre.found + pre.used + pre.unread
  post.found = pre.found + (s.sort = AWrite => s else none)
  post.used = pre.used + (s.sort = OfUse => s else none)
  post.unread = pre.unread + (s.sort in Skipped + Unparsed + Dynamic => s else none)
}

-- "A write is found in a script by reading the file, and what was not read is told."
assert NothingInSilence {
  all pre, post: Reading, s: Statement | find[pre, post, s] implies
    (s in post.found + post.unread or s.sort = OfUse) and no s & post.found & post.unread
}
check NothingInSilence for 4

-- "A statement that puts rows into a table says where they come from, whether it also defines the table or not."
assert FillingIsEnough {
  all pre, post: Reading, s: Statement |
    find[pre, post, s] and some s.fills and s.sort not in Unparsed + Dynamic implies s in post.found
}
check FillingIsEnough for 4

-- "After SQL is read, each statement that puts rows into one relation, its target, from a query over relations is a write with an identity of its own"
run Story {
  some disj a, b, c: State, disj v, w: Write |
    no a.columns and replace[a, b, v] and contribute[b, c, w] and v.target = w.target and b.rows != c.rows
} for 4
