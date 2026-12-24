# Dialect

## Purpose

Read SQL by the rules of the product that it was written for, so that no name and no clause is taken for what it would
mean elsewhere.

## Operational principle

After a request names its dialect, every name and every write of the request is read under that dialect's grammar and
its rules for quoting and case. The dialect decides whether two spellings name one relation, or one column of it. A
request in a dialect that the build does not include is refused as a whole, and never read as generic SQL.

## State

- For the build: its dialects.
- For each dialect: its grammar, and its rules for quoting and case. T-SQL's rule for case is that of SQL Server's
  default collation: a name ignores case, whether it is delimited or not; a database with another collation is not
  modeled. Redshift's, with `enable_case_sensitive_identifier` off as by default, and Databricks's are as T-SQL's; a
  Redshift database with that setting on is not modeled. PostgreSQL's lowers a name unless it is quoted, and a quoted
  name is exact. Snowflake's raises a name to capitals unless it is quoted, and a quoted name is exact; an account with
  `QUOTED_IDENTIFIERS_IGNORE_CASE` on is not modeled. DuckDB's ignores case, whether a name is quoted or not.
- For each request that is read: its one dialect, and the default database and schema that it gives, if any.

## Actions

- name (request, dialect): the request is read under this dialect, one of the build's, or refused.
- read (spelling): the spelling names a relation, or a column of one. The name of a relation is completed by the
  request's default database and schema where it gives fewer parts, then each part is normalized by the dialect's rules
  for quoting and case. Two spellings that normalize alike are one name. Without a default schema, `orders` and
  `public.orders` are two. The name of a step inside a query is compared by the same rules for quoting and case.

## Words to use

- dialect: the grammar, and the rules for quoting and case, under which every name and every write of one request is
  read.
- relation: a named set of rows with named columns that SQL names, because a query reads it or a write puts rows
  into it. Tables, views, materialized views, temporary tables and table variables are relations.
- column: a named column of a relation. A column that a write defines is named as the write's query writes it,
  quoted where it was quoted.

## Words to avoid

- flavor: say dialect
- adapter: say dialect
- object: say relation
- dataset: say relation
- field: say column
- attribute: say column

## What it is not

The engine that parses it, polyglot-sql, which can be replaced behind the protocol. Not the warehouse product.

A relation is not a CTE, a derived table or a subquery, which exist inside one write and are steps between the ends of
an edge, never an end. It is not a dbt node either: which node a relation is stays the caller's question, since two
nodes can name one relation. A column is not the label that an unaliased expression gets from the engine, and two names
are never matched by folding case or stripping quotes outside the dialect's rules.

## Done here and nowhere else

Saying what sets one product's SQL apart from another's, so that one dialect more changes no other concept; and deciding
whether two spellings are one name.
