# Answer

## Purpose

Say of one write what could be told of where its columns come from, and what could not, so that nobody takes what is
unknown for nothing.

## Operational principle

After a write is read against the catalog, whoever asks is told its edges, and each place where an edge may be missing
with its reason, or else why nothing of it is traced. Only where the answer has no gap and no refusal may they say that a
column has no upstream: unknown is not none.

## State

- For each write: its edges, its gaps, each with its reason, and its refusal, if any. Every write has exactly one
  answer, which depends on the write, on the catalog when the write is read, and on the dialect.
- For each write: its output columns, when all are known; for a contribute write, the target's columns that it reaches.
- For each write: its clauses that hold a use from which a `rows` edge comes, each with the columns of relations that it
  reads.

## Actions

- trace (write): the edges and the gaps of the write are told.
- refuse (write, reason): the write cannot be read as one, and nothing of it is traced.

## Words to use

- answer: what the tool says of one write: its edges, its gaps and its refusal.
- gap: a place where an edge may be missing, with its reason: a `*` whose columns are unknown; a relation that the
  catalog does not know; a reference that resolves to nothing known; two relations whose names differ only in case,
  which the engine cannot tell apart; a clause whose reach the analysis cannot place; an analysis that failed.
- refusal: the write is not one query or statement that the tool reads, is a statement whose target is not the write's,
  has an output column that its query does not name, or two named alike, or is not valid against the catalog.

## Words to avoid

- result: say answer
- report: say answer

## What it is not

An edge. An edge joins two columns, and an answer holds the edges of one write. Not a part of its write: the same
write read against another catalog has another answer. Not a claim that a column has no upstream, unless the answer has
no gap and no refusal.

## Done here and nowhere else

Deciding what is told of a write, and what is told of it when an edge may be missing.
