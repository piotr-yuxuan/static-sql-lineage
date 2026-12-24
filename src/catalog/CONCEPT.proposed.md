# Catalog

## Purpose

Keep what the statements given say of the columns of each relation, so that a `*` or a bare name of a column is never
guessed.

## Operational principle

After relations are declared with their columns, and others are defined by writes, whatever the order in which the
files give them, the catalog says of each relation which columns it has. A replace write gives its target the output
columns of its query. Where a query cannot tell the columns of the relation that it defines, the list of them counts. A
contribute write, refused or not, leaves its target as it was, even one that does not parse. Where two replace writes,
or two lists, give one relation different columns, nobody knows which ones it has.

## State

- For each relation: the declarations and the replace writes that say what its columns are.
- For each relation that is known: its columns, in their order, so that the same ones in another order are different;
  and the spelling of the relation, and of each of its columns, in the last statement that gives them. An edge shows
  them so, however a query spells them.

## Actions

- declare (relation, columns): a list gives the columns of the relation. A request declares its catalog; in a script,
  each `CREATE TABLE` with a column list does. A list counts where no replace write tells the columns of the relation,
  and for a write that reads its own target.
- record (write): a replace write defines its target, by the output columns of its query. One that is refused, that
  does not parse, or whose `*` leaves its output columns unknown, tells none, and without a list its target is unknown.
  Where not even the target can be read, nobody knows which relation it was, and the catalog stays as it is. So it does
  after a statement that is neither a list nor a write, even one that drops or alters a relation: such a statement is
  told as not read.

## Words to use

- catalog: what is known of relations' names and columns. There is one for all that is given together.

## Words to avoid

- metadata: say catalog

## What it is not

The warehouse: the tool never connects to one and never fetches a shape. Not the columns that a query happens to read,
which say nothing of the columns that a relation has. Not a record of steps: that a column was added, then dropped, is
never worked out from the statements that did it.

## Done here and nowhere else

Deciding which columns a relation has, from all that is said of it.
