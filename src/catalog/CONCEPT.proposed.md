# Catalog

## Purpose

Keep what is known of the columns of each relation while the writes are read one after another, so that a `*` or a
bare name of a column is never guessed.

## Operational principle

After relations are declared with their columns, each write is read against the catalog as it stands just before that
write, and then makes of its target what the next write finds: a replace write sets its target's columns to its output
columns, and a contribute write, refused or not, leaves its target as it was.

## State

- For each relation that is known: its columns; and the spelling of the relation, and of each of its columns, in the
  declaration or the write that last made it known. An edge shows them so, however a query spells them.

## Actions

- declare (relation, columns): the relation is known with these columns, in the place of an earlier declaration. A
  request declares its catalog; in a script, each `CREATE TABLE` with a column list does.
- record (write): a replace write sets its target's columns to its output columns; a refused replace write, one that
  does not parse, or one whose `*` leaves its output columns unknown, makes its target unknown; a contribute write,
  refused or not, leaves its target as it was, and so does a statement that is not a write.

## Words to use

- catalog: what is known of relations' names and columns. There is one per request, and each write reads it as it stands
  just before that write.

## Words to avoid

- metadata: say catalog

## What it is not

The warehouse: the tool never connects to one and never fetches a shape. Not the columns that a query happens to read,
which say nothing of the columns that a relation has.

## Done here and nowhere else

Deciding what a write makes known, or unknown, of its target.
