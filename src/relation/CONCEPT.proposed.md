# Relation

## Purpose

Tell when two spellings in SQL name the same table or view, or the same column of it, so that nobody takes one
thing for two, or two things for one.

## Operational principle

After a relation is made known under one spelling, and a query names it under another that normalizes alike, both name
one relation. A relation is one under any of its spellings, by the rules that the dialect gives. Whoever reads an edge
finds the relation, and each of its columns, spelled as the catalog or the write that made it known does.

## State

- For each relation: its name, as SQL text read under the request's dialect, completed by the request's default
  database and schema where it names fewer parts, then normalized by that dialect's rules for quoting and case.
- For each relation: its columns, each with a name that is SQL text, read and normalized as a part of a relation's
  name is.

## Actions

- read (spelling): the spelling names a relation, or a column of one.

## Words to use

- relation: a named set of rows with named columns that SQL names, because a query reads it or a write puts rows
  into it. Tables, views, materialized views, temporary tables and table variables are relations.
- column: a named column of a relation. A column that a write defines is named as the write's query writes it,
  quoted where it was quoted.

## Words to avoid

- object: say relation
- dataset: say relation
- field: say column
- attribute: say column

## What it is not

A CTE, a derived table or a subquery, which exist inside one write and are steps between the ends of an edge, never
an end. Not a dbt node: which node a relation is stays the caller's question, since two nodes can name one relation.
A column is not the label that an unaliased expression gets from the engine, and two names are never matched by
folding case or stripping quotes outside the dialect's rules.

## Done here and nowhere else

Deciding whether two spellings name one relation, or one column of it.
