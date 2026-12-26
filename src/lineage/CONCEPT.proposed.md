# Lineage

## Purpose

Follow a column back to where it comes from, or on to what it reaches, so that whoever doubts a figure, or is about to
change a column, need not read every script on the way.

## Operational principle

After writes are given, from one project or from several, somebody names a column. A column is followed back to the
columns that no write fills, or on to the last ones that it reaches. The way back ends sooner at a column that its
writes fill from no column, as with a constant, and where it comes again to a column that it has met. Where several
writes fill one relation, each of them is followed. Where nobody can tell what lies further, the walk says so, with the
write that hides it. What a column reaches is told with every gap of the writes that read a relation on the way, and
with every write that mentions the column, or one that its value reaches, even where no edge leads further: once the
column is dropped, that write may no longer run. What was not read is told with every walk, so that an empty one is not
taken for a column that nothing uses.

## State

- For each pair of columns that an edge of some write joins: its kind, and the writes that give it.
- For each write: the relation that it fills, whether it replaces it, those that it reads, and the columns that it
  mentions.
- Each thing that may hide an edge: a gap or a refusal, with its write; a statement that was not read.

## Actions

- join (write, edge): the edge of this write is part of the lineage. Where several writes give one pair of columns, the
  first of `copy`, `derive`, `rows` is kept, with every one of those writes.
- mention (write, column): the text of this write names the column, and cannot run once the column is dropped.
- hide (gap, refusal or statement): this may hide an edge, and nobody can say which.
- trace (column): the column is followed upstream, from child to parent, each edge once. Columns that reach each other are
  told as a cycle.
- uses (column): the column is followed downstream, from parent to child, in the same way.
- end (walk): no edge leads further. A relation is on the way when a column of it was met, the first one included.
  `uses` tells each write that mentions the column from which it began, or a column that this one's value reaches, by
  `copy` and `derive` edges alone. It tells the refusal and every gap of each write that reads a relation on the way.
  `trace` tells the refusal of each write that fills one, and its gaps on the whole write or on a column that was met.
  Both tell each relation on the way that more than one write replaces, and all that was not read: statements that do
  not parse with their places, the others counted.

A walk may also begin at every column of one relation at once. It may begin at a column of a step, named by its write
and by the step's name: it takes the edges whose paths go through that column. Where several steps of the write have
this name, the edges of each are taken. The write of the step counts among those on the way.

## Words to use

- lineage: the edges of all the writes given; where several writes give one pair of columns, the first of `copy`,
  `derive`, `rows`.
- trace: a column's edges upstream, followed from write to write as far as they lead.
- uses: a column's edges downstream.
- walk: the edges met from where it begins, in one direction, each with how many edges away it lies.

## What it is not

What is said of one write alone. Not the order in which the writes run. Not a reader of projects: it knows the writes
that it is given, and nothing of the projects that they come from.

## Done here and nowhere else

Joining the edges of several writes, and following a column from one write to the next.
