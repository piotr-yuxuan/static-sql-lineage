# Write

## Purpose

Say of each statement that fills a table from a query which table it fills, and from which others, so that whoever asks
how the tables relate need not read every script.

## Operational principle

After SQL is read, each statement that puts rows into one relation, its target, from a query is a write with an
identity of its own; a replace write makes its target exactly the query's rows, and a contribute write adds rows to a
target that may have other writes, or changes or removes some, and leaves its columns as they are. A statement that
puts rows into a table says where they come from, whether it also defines the table or not. A write is found in a
script by reading the file, and what was not read is told. No statement is run, and no step is replayed: the files are
read for what they say of the relations.

## State

- For each write: its identity, which the caller gives it, unique in the request, or, for a write read from a script,
  its place, `<path>:<line>:<column>`.
- For each write: its mode, replace or contribute, and its target, where it can be read.
- For each write that parses: its query, with the relations that it reads, its steps and its output columns.
- For each write that parses: its location, where the write and each of its clauses start, where each clause that
  decides rows ends, and where each output column's expression starts and ends.
- For each script: what was not read in it. A statement that is no write, no list of columns and no `USE` is counted
  under its first words. A statement that should be a write or a declaration and does not parse is told with its place,
  and so is dynamic SQL, or a file that does not decode.

## Actions

- find (script): the file is cut into statements, where its dialect ends them, and each statement that is a write is read
  as one. A `CREATE TABLE` with a column list declares its relation, and a `USE` completes the names in the rest of the
  file. Any other statement was not read.
- read (statement): the statement is known as a write, with its target, its mode, its query and its location. Of a
  statement that does not parse, the first words say whether it is a write, its mode and, where they can be read, its
  target. In a script it is told as not read, and has no place in the order.
- replace (write): the target holds exactly the query's rows, and the query's output columns become its columns. Each
  output column is named, by the query or by a list that the statement gives, and no two alike under the dialect, or
  the write is refused. The other writes are read all the same.
- contribute (write): rows are added to the target, changed in it or removed from it. The output columns are mapped
  onto the target's by an `INSERT` column list, by position, by `SET`, or by the clauses of a `MERGE`.
- order (writes): the writes are told one after another. Each write comes after the writes of what it reads. A
  contribute write comes after those that define its target. Where a write reads its own target, that does not count.
  Only what this leaves open is told in the order of the files. Writes that read each other are a cycle, told as one,
  with the relations that they write. Among them these rules give way: they are told in the order of the files, and
  none of them knows the columns that a later one gives. The order of the files changes nothing else, but which
  spelling of a name is shown. A relation that more than one write replaces is told too, with those writes, since a
  database holds one definition at a time, and the files do not say which.

## Words to use

- write: one statement that puts rows into one relation from a query, or changes or removes them: `CREATE VIEW` and
  `ALTER VIEW ... AS`, `CREATE TABLE ... AS SELECT`, `CREATE MATERIALIZED VIEW`, a dynamic table, `SELECT ... INTO`,
  `INSERT ... SELECT`, `UPDATE`, `DELETE`, `MERGE`, or a bare query given with the target that it builds.
- script: a file of SQL statements, such as the dump of a schema, or what a person or a tool wrote.
- target: the relation whose rows a write puts in, changes or removes.
- mode: whether a write replaces its target or contributes to it. A bare query given with its target replaces it.
- step: a CTE, a derived table, a subquery or a branch of a set operation inside the write's query, with its kind, its
  name where it has one, as the write spells it, and its place. A step belongs to its write alone and is never a
  relation.
- cycle: writes that read each other, so that none can come first, with those that would have to come between them.
- place: a line and a column, both from 1, counted in characters, in the SQL text that holds them.

## Words to avoid

- producer: say write
- transformation: say write
- job: say write

## What it is not

The relation, which may have several writes or none. Not a statement that takes no rows from a query and looks at none:
`INSERT ... VALUES`, `TRUNCATE`, or `CREATE TABLE` with a column list. A query of constants makes a write too, which
reads no relation, and an `UPDATE` or a `DELETE` reads at least its own target.

Nor is a statement that only changes a relation, such as `ALTER TABLE`, `DROP` or a renaming: what it does is not worked
out, and it is told as not read.

## Done here and nowhere else

Reading from a statement what it fills, whether it replaces it, and what its query reads; finding the writes of a
script, and telling what was not read in it; and deciding which write comes before which.
