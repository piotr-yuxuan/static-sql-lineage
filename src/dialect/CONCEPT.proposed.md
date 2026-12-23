# Dialect

## Purpose

Read SQL by the rules of the product that it was written for, so that no name and no clause is taken for what it would
mean elsewhere.

## Operational principle

After a request names its dialect, every name and every write of the request is read under that dialect's grammar and
its rules for quoting and case; a request in a dialect that the build does not include is refused as a whole, and never
read as generic SQL.

## State

- For the build: its dialects.
- For each dialect: its grammar, and its rules for quoting and case. T-SQL's rule for case is that of SQL Server's
  default collation: a name ignores case, whether it is delimited or not; a database with another collation is not
  modeled. Redshift's, with `enable_case_sensitive_identifier` off as by default, and Databricks's are as T-SQL's; a
  Redshift database with that setting on is not modeled. PostgreSQL's lowers a name unless it is quoted, and a quoted
  name is exact.
- For each request: its one dialect.

## Actions

- name (request, dialect): the request is read under this dialect, one of the build's, or refused.

## Words to use

- dialect: the grammar, and the rules for quoting and case, under which every name and every write of one request is
  read.

## Words to avoid

- flavor: say dialect
- adapter: say dialect

## What it is not

The engine that parses it, polyglot-sql, which can be replaced behind the protocol. Not the warehouse product.

## Done here and nowhere else

Saying what sets one product's SQL apart from another's.
