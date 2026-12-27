# Why it reads the text alone

static-sql-lineage reads files of SQL, and nothing else: no database, no warehouse, no pipeline that runs, no
project of dbt. This choice gives it its uses, and sets its limits.

```mermaid
%% Drawn by hand
flowchart LR
subgraph before["Before anything runs"]
text["The text of the SQL"] --> tool["static-sql-lineage"]
tool --> could["What the statements<br/>say of each column"]
end
subgraph after["Once it has run"]
warehouse["The warehouse"] --> logs["Its history of queries"]
logs --> did["What some of them did"]
end
text -. "deployed to" .-> warehouse
```

## Who asks

Somebody has to change SQL that already runs. They have inherited a dbt project of two hundred models, or a SQL
Server estate to port to Snowflake, and they ask where a figure comes from, what a column feeds, and what could go.
Often it is an agent that asks, on their behalf.

A person who answers by reading spends an afternoon. An agent spends its tokens, and both may miss the one file that
mattered. The text holds the answer, so a program can find it, in the same way each time and in a second or two.

## What the text gives that a database does not

- **The answer comes before the change.** The SQL of a branch that nobody has deployed is text already. A warehouse
  knows only what has run there.
- **It needs no access.** There is no credential to give to an agent, and nothing for it to break.
- **It is the same each time.** The same files give the same answer, so that two texts can be
  [compared](../how-to/check-a-refactoring.md) before and after a refactoring.
- **It covers what seldom runs**, as the branch of a load that only the end of the year takes.

## What it costs

The text does not say everything. It says `select *`, and the columns are in the database. It calls a procedure, or
builds a statement from pieces of strings, and only the server sees the result. The tool then has two ways to be
honest: to be told, or to say that it does not know.

- **To be told**: a `CREATE TABLE` among the files gives the columns of a base table. This is why [the first
  step](../how-to/prepare-your-sql.md) is to add them.
- **To say so**: [a gap, a refusal or a count](what-an-answer-does-not-know.md) stands in the place of what is
  missing.

It never fills the hole with a guess. A guess would look like the rest of the answer, and somebody about to drop a
column could not tell the two apart.

## Why it knows nothing of dbt

dbt's own files are templates: a model is not SQL until dbt has compiled it. The tool could have learned to compile
them, and would then have to follow each version of dbt and each package of macros. It reads what dbt writes
instead, which is what the warehouse will run.

The price is [two commands of jq](../how-to/ask-about-a-dbt-project.md), since a compiled model does not say which
table it fills. The gain is that the same tool reads the output of dbt, a dump of SQL Server and a folder of scripts
written by hand.

## Why its answers are short

An agent pays for each word that it reads, and a person tires. The text of an answer therefore holds 4,000
characters at most, puts the nearest relations first, writes each name as short as it can be without doubt, and
counts what it leaves out. `--all` gives the rest to whoever asks for it.

JSON is another matter. A program reads it, so it is whole, and its form is [a
contract](../reference/protocol.md#what-may-change-within-protocol-1).

## What it leaves to others

- **To translate SQL** from one dialect to another, or to check a translation against a database.
- **To judge SQL.** It answers for a statement that the database would refuse, if it can read it, and does not say
  that a figure is wrong. It says which statements to read.
- **To compare data**, types, or speed.

## What waits

These are put off, not refused. Each needs something that the tool lacks today:

| What | Why it waits |
|---|---|
| stored procedures and the bodies of functions | a procedure has branches, tables that live for its time alone, and SQL that it makes as it goes. Somebody has to rule whether an answer says what *may* happen or what does |
| BigQuery | one quoted name holds three parts there, whose letter case does not count in the same way |
| ClickHouse | its names have two levels, and its materialized views add rows to another table, where those of the other products define their own |
| the format of OpenLineage | no use of it has come up yet |

[The decisions](../decisions.md) keep the rulings behind this page.
