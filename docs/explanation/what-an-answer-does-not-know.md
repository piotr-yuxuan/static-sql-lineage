# What an answer does not know

"Nothing uses this column" is the most dangerous sentence that a lineage tool can say. Somebody will drop the
column. So this tool keeps apart two answers that look alike, *there is none* and *I found none*, and says which one
it gives.

```mermaid
%% Drawn by hand
flowchart TD
stmt["A statement that is not<br/>a CREATE TABLE with columns,<br/>nor a USE"] --> kind{"Is it a write that<br/>the tool can read?"}
kind -->|"no write, or none that it reads yet"| skipped["<b>skipped</b><br/>counted by its first words"]
kind -->|"a write, but not readable"| refused["<b>refused, not_read</b><br/>told with its place"]
kind -->|yes| each{"Is each name and clause<br/>of it understood?"}
each -->|"not all"| gap["<b>gap</b><br/>its other edges are kept"]
each -->|all| known["<b>its edges</b><br/>and no line more"]
each -->|"a form that passes by mistake"| silent["<b>in silence</b><br/>the list of known differences"]
```

## Three ways to say "I do not know"

- **A gap: one edge of a write may be missing.** The rest of the write is told. `select a, nope from s` gives the
  edge of `a`, and a gap for `nope`.
- **A refusal: nothing of the write is told.** Its text does not parse, or two of its columns have one name, or it
  contradicts the list of columns. A half that might be wrong would be worse than none.
- **A count: this statement may matter, and was not read.** An `EXEC` may fill any table. Every walk therefore ends
  with `skipped`, even when it is 0, since 0 is worth knowing.

`uses` is the stricter of the two walks. It gives every gap of each write that reads a relation on the way, where
`trace` gives those on the whole write and those that touch the columns followed. The asymmetry comes from what
hangs on the answer: whoever asks `trace` wants to understand, and whoever asks `uses` is about to break something.

## Why it does not guess

The columns of a table can often be guessed from the queries that read it. With `select a from r`, `r` must have a
column `a`. The tool does not say so, and gives a gap.

- **The guess would hold here, and fail one line further.** In `select a from r join q using (k)`, `a` may be of
  either.
- **An edge that comes from a guess looks like the others.** Whoever reads the answer could no longer tell what is
  known from what is likely.
- **The cure is cheap**: one `CREATE TABLE` in the files.

One case looks like a guess and is none. Where `t` is declared with its columns `a` and `b`, and a view fills it by
`select * from raw`, a query over one relation alone, each column can only come from the column of the same name.
The tool gives these edges, and keeps the gap, since it still does not know what else `raw` holds.

## Why the order of the files does not matter

A folder has no order that means anything: `b.sql` may define what `a.sql` reads. So the tool reads all that it is
given as one state, and does not replay the statements one after another.

Two consequences may surprise.

- **Two definitions that differ leave a table unknown.** If `v` is defined twice, with other columns each time, the
  database holds one of them, and the files do not say which. The tool does not take the last one: it says
  `replaced_twice`, and the readers of `v` have a gap.
- **`ALTER TABLE` and `DROP` change nothing.** They are counted as skipped. To work out that a column was added,
  then dropped, one would have to know in which order the files ran, and how many times.

## Why `m` and `public.m` are two tables

In most databases they are the same, and in some they are not: it depends on a setting that lives in the server or
in the session. The tool takes the names as they are written, and `--schema public` tells it what the server would.

An answer about one of the two names may therefore lack what the files say of the other, and only a command that
starts from one of them says so. [Settle what is missing](../how-to/settle-what-is-missing.md) gives the remedy.

## What passes in silence

The tool also has faults. Some forms of SQL lose an edge or a mention, and no line tells it. They are
[listed](../reference/differences.md#in-silence), each with the statement that shows it, because a fault that is
written down can be worked around, and one that is found in production cannot.

So the whole of what may be said is this. **An answer in which nothing is missing, by any of its lines, is complete,
but for what that page tells as silent and for a relation that the files write under two names.**
