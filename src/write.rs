// SPDX-License-Identifier: EUPL-1.2
//! A write as the request gives it: the pieces that its statement is read into, and the
//! query of each, the relations it reads, and the names of its output columns.

use std::cell::LazyCell;
use std::collections::{BTreeSet, HashSet};
use std::fmt;

use polyglot_sql::expressions::{
    AlterViewAction, Column, Cte, Expression, From, Identifier, Join, JoinKind, Literal, Merge, Null, Select, TableRef,
    ViewColumn, Where, With,
};
use polyglot_sql::lineage::expand_cte_stars;
use polyglot_sql::optimizer::{QualifyColumnsOptions, QualifyTablesOptions, qualify_columns, qualify_tables};
use polyglot_sql::scope::{Scope, SourceKind, build_scope, walk_in_scope};
use polyglot_sql::traversal::{ExpressionWalk, get_merge_target, transform_all};
use polyglot_sql::validation::{ValidationSchema, mapping_schema_from_validation_schema_with_dialect};
use polyglot_sql::{
    ColumnUseContext, LineageNode, SetOperator, Token, TokenType, generate, lineage_at_with_schema, parse_one,
};
use serde::{Deserialize, Serialize};

use crate::answer::{Refusal, RefusalReason};
use crate::catalog::Catalog;
use crate::dialect::Dialect;
use crate::edge::{End, Hop, Kind, Paths};
use crate::relation::{Name, RelationName, names_cte, repeated};
use crate::workaround;

/// The words that open a clause of a statement, but `WITH`, `GROUP BY`, `ORDER BY` and a join.
const CLAUSES: &str =
    "SELECT INTO FROM WHERE HAVING QUALIFY WINDOW LIMIT UNION EXCEPT INTERSECT SET VALUES OUTPUT WHEN ON USING";

/// The words of a join before its `JOIN` or `APPLY`.
const JOINS: &str = "INNER LEFT RIGHT FULL CROSS OUTER NATURAL";

/// The most reads that one search of routes follows, and the most paths that one reference
/// gives: past either, the reference's paths are unknown.
const ROUTES: usize = 1000;

/// The request's form of a write: its id, its target and its SQL, a query or a statement;
/// and whether its answer gives the paths of its edges, as a request's always does.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Write {
    pub id: String,
    pub target: String,
    pub sql: String,
    #[serde(skip)]
    pub paths: bool,
}

/// The names of a write's output columns, or, when a `*` leaves them unknown, the
/// relation that it reads, if any.
pub enum Outputs {
    Named(Vec<Name>),
    Unknown(Option<String>),
}

/// Where a subquery sits in the `SELECT` that holds it: in a clause, whose uses have the
/// context it gives, or the same clause through a tuple's `IN`, which reads more columns
/// of the subquery than the engine reports, its first; in the select list of the
/// outermost query or of one of its branches, at an output column's place; or in that of
/// a CTE or a derived table, whose name it gives with the column's.
#[derive(Clone)]
pub enum Holder {
    Clause(ColumnUseContext),
    Tuple(ColumnUseContext),
    Output(usize),
    Column(Name, Name),
}

/// A key that a join merges in a `SELECT` of a write's query: the CTE or derived table
/// whose select it is, none for the outermost; whether the engine's lineage names that
/// select's step, which it does not for a branch of a set operation or a subquery; the
/// column that its list names, the key that the column reads, and whether an expression
/// around the key computes the column; the kind of the join; and the relation or CTE that
/// the join joins, when it joins one.
pub struct Key {
    owner: Option<Name>,
    placed: bool,
    column: Name,
    read: Name,
    computed: bool,
    join: JoinKind,
    right: Option<RelationName>,
}

/// One `SELECT` that a write is read into, as text; the target's columns onto which its
/// output columns map by position, or none where its query names them; whether it reads
/// the target's own row, whose conditions then give no edge; and its tree in the
/// statement, before generation, none where its text is the statement's.
pub struct Piece {
    pub text: String,
    pub columns: Option<Vec<Name>>,
    pub own: bool,
    pub tree: Option<Expression>,
}

impl Piece {
    /// The target's columns, `known`, onto which `pieces`, a contribute write's, map, in its
    /// order; or, for an unknown target, those that the pieces name.
    pub fn target_columns(pieces: &[Piece], known: Option<&[Name]>) -> Vec<Name> {
        let mapped = pieces.iter().flat_map(|piece| piece.columns.iter().flatten());
        match known {
            Some(known) => {
                known.iter().filter(|column| mapped.clone().any(|other| other == *column)).cloned().collect()
            }
            None => mapped.cloned().collect(),
        }
    }
}

/// A step of a write's query: a CTE, a derived table, a subquery or a branch of a set
/// operation, its kind as protocol 1 spells it; its name, a CTE's or a derived table's, as
/// the write spells it; its place in the write's SQL, none where its own scope writes no
/// name, but a derived table of `VALUES` with an alias, placed at its `VALUES`; the offset of
/// that place, by which a script places it in its file; the path of its scope, as [`scopes`]
/// writes it; and the names of its columns, as [`named`] gives them, none where a `*` leaves
/// them unknown. A step that several pieces hold is equal in each.
#[derive(Clone, PartialEq, Serialize)]
pub struct Step {
    pub kind: &'static str,
    pub name: Option<Name>,
    pub place: Option<String>,
    #[serde(skip)]
    pub at: Option<usize>,
    #[serde(skip)]
    scope: String,
    #[serde(skip)]
    columns: Vec<Option<Name>>,
}

impl Step {
    /// The name of the derived table at `at` among those of `scope`, parsed from `sql`: the
    /// alias of the source that holds its query. Its scope keeps that query and the places of
    /// its names, which tell apart two equal queries; two that write none are told apart by
    /// their order, their aliases' as their scopes'.
    pub fn alias(scope: &Scope, at: usize, sql: &[char], dialect: Dialect) -> Option<Name> {
        Name::of(Step::alias_identifier(scope, at)?, sql, dialect)
    }

    /// The identifier of the alias of the derived table at `at` among those of `scope`, as
    /// [`Step::alias`] finds it, with its offset in the SQL.
    pub fn alias_identifier(scope: &Scope, at: usize) -> Option<&Identifier> {
        let query = &scope.derived_table_scopes[at].expression;
        let twins = scope.derived_table_scopes[..at].iter().filter(|other| same(&other.expression, query));
        let named = scope.sources.values().filter_map(|source| match &source.expression {
            Expression::Subquery(subquery) if same(&subquery.this, query) => subquery.alias.as_ref(),
            _ => None,
        });
        let mut named: Vec<_> = named.collect();
        named.sort_by_key(|alias| alias.span.map(|span| span.start));
        named.get(twins.count()).copied()
    }

    /// `steps`, those of one or more pieces of a write, in the order of their places, those
    /// without one last; each step that several pieces hold, as a `MERGE`'s source, once.
    pub fn merged(mut steps: Vec<Step>) -> Vec<Step> {
        steps.sort_by_cached_key(|step| (step.at.is_none(), step.at, step.scope.clone()));
        steps.dedup();
        steps
    }
}

/// The columns of a piece as its statement names them: a replace write's column list,
/// none where its query names them, or why the list is refused; or the identifiers of a
/// contribute write's list, which name columns of the target, every column for none.
pub enum Columns {
    Named(Result<Option<Vec<Name>>, Refusal>),
    Listed(Vec<Identifier>),
}

/// Where a token of SQL text starts: its line and its column, both from 1, counted in
/// characters.
#[derive(Clone, Copy)]
pub struct Place {
    line: usize,
    column: usize,
}

impl Place {
    /// The place of the character at `offset` in a text whose lines start at `starts`: 0,
    /// then the offset after each `\n`.
    pub fn at(starts: &[usize], offset: usize) -> Place {
        let line = starts.partition_point(|start| *start <= offset);
        Place { line, column: offset - starts[line - 1] + 1 }
    }

    /// Where each line of `chars` starts, as [`Place::at`] reads them: a `\n` ends one, so a
    /// `\r` is its last column.
    pub fn starts(chars: &[char]) -> Vec<usize> {
        let ends = chars.iter().enumerate().filter(|(_, char)| **char == '\n');
        std::iter::once(0).chain(ends.map(|(at, _)| at + 1)).collect()
    }
}

impl fmt::Display for Place {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{}:{}", self.line, self.column)
    }
}

/// A piece's or a statement's SQL as characters, with the catalog, the dialect and the
/// defaults that it is read against.
pub struct Sql<'a> {
    pub chars: Vec<char>,
    pub catalog: &'a Catalog,
    pub dialect: Dialect,
    defaults: &'a [Name],
}

impl<'a> Sql<'a> {
    /// The characters of `text`, read against `catalog`, `dialect` and `defaults`.
    pub fn of(text: &str, catalog: &'a Catalog, dialect: Dialect, defaults: &'a [Name]) -> Sql<'a> {
        Sql { chars: text.chars().collect(), catalog, dialect, defaults }
    }
}

/// A write's statement read without the catalog: the table that it names as its target,
/// none for a query's; whether it replaces its target; whether its pieces read its own
/// row; and each piece, its tree or none for the statement's own text, with its columns.
pub struct Reading<'a> {
    pub table: Option<&'a TableRef>,
    pub replaces: bool,
    pub own: bool,
    pub pieces: Vec<(Option<Expression>, Columns)>,
}

impl Write {
    /// The pieces that the write's statement is read into, its target as the statement
    /// names it, and whether it replaces its target, as [`Write::read`] reads them. A
    /// contribute statement's pieces map onto the target's columns, as `catalog` knows
    /// them, or, the target unknown, onto those that the statement names; a piece that
    /// would need the target's columns is left out. Refused when the statement does not
    /// parse, is not a write that the tool reads, names another target than `target`,
    /// which completes it as it completes the request's names, or a column that the
    /// target lacks.
    pub fn pieces(
        &self,
        target: &RelationName,
        catalog: &Catalog,
        dialect: Dialect,
        defaults: &[Name],
    ) -> Result<(RelationName, bool, Vec<Piece>), Refusal> {
        let refused = |reason, detail: String| Refusal { reason, detail };
        let mut sql: Vec<char> = self.sql.chars().collect();
        let tokens = dialect.tokens(&self.sql).unwrap_or_default();
        let (upper, depths) = (upper_words(&tokens), nestings(&tokens));
        let words: Vec<&str> = upper.iter().map(String::as_str).collect();
        workaround::uncommented(&mut sql, &tokens);
        workaround::unparenthesised(&mut sql, &tokens, &words, &depths);
        workaround::without_grants_and_tags(&mut sql, &tokens, &words, &depths, dialect);
        let blanked: String = sql.iter().collect();
        let statement = (tracing::trace_span!("parse_one").in_scope(|| parse_one(&blanked, dialect.polyglot())))
            .map_err(|error| refused(RefusalReason::Unparsed, error.to_string()))?;
        let known = catalog.get(target).map(|(_, columns)| columns);
        let reading = Write::read(&statement, &blanked, dialect, known.map_or(0, <[Name]>::len))?;
        let found = match reading.table {
            None => target.clone(),
            Some(table) => (RelationName::of(table, &sql, dialect, defaults).filter(|found| found == target))
                .ok_or_else(|| refused(RefusalReason::OtherTarget, format!("the statement does not write {target}")))?,
        };
        let mut pieces = Vec::new();
        for (tree, named) in reading.pieces {
            let columns = match named {
                Columns::Named(columns) => columns?,
                Columns::Listed(identifiers) => columns(&identifiers, known, &sql, dialect)?,
            };
            if !reading.replaces && columns.is_none() {
                continue;
            }
            let tree = workaround::equals_aliased(tree, &statement, dialect);
            let tree = workaround::strings_aliased(tree, &statement, dialect);
            let text = Write::text(tree.as_ref(), &blanked, dialect)?;
            pieces.push(Piece { text, columns, own: reading.own, tree });
        }
        Ok((found, reading.replaces, pieces))
    }

    /// The target, the mode and the pieces of `statement`, parsed from `sql`, before their
    /// columns are mapped onto the target's: a query is one piece, its own text, and
    /// writes the table of its `INTO`, if any; a view, or a table made by
    /// `CREATE TABLE ... AS`, is its query, onto its column list, if any. An `INSERT` is
    /// its query; an `UPDATE`, the `SELECT` of its values over its sources, its target among
    /// them; a `DELETE`, of a `NULL` for each of the target's `width` columns; a `MERGE`,
    /// one for its `ON` as a `DELETE`, then one for each `WHEN` clause. Refused when the
    /// statement is not a write that the tool reads.
    pub fn read<'a>(
        statement: &'a Expression,
        sql: &str,
        dialect: Dialect,
        width: usize,
    ) -> Result<Reading<'a>, Refusal> {
        let chars: Vec<char> = sql.chars().collect();
        // The values of a piece that decides the rows of every column of the target.
        let nulls = vec![Expression::Null(Null); width];
        let not_a_write =
            || Refusal { reason: RefusalReason::NotAQuery, detail: "not a write that the tool reads".to_string() };
        let (table, replaces, own, pieces) = match statement {
            Expression::CreateView(view) => {
                let columns = view_columns(&view.columns, &view.name, sql, dialect);
                (Some(&view.name), true, false, vec![(Some(view.query.clone()), Columns::Named(columns))])
            }
            Expression::AlterView(view) => {
                let query = (view.actions.iter())
                    .find_map(|action| match action {
                        AlterViewAction::AsSelect(query) => Some(query),
                        _ => None,
                    })
                    .ok_or_else(not_a_write)?;
                let columns = view_columns(&view.columns, &view.name, sql, dialect);
                (Some(&view.name), true, false, vec![(Some((**query).clone()), Columns::Named(columns))])
            }
            Expression::CreateTable(create) => {
                let query = with(create.as_select.clone().ok_or_else(not_a_write)?, create.with_cte.clone());
                let columns = create.columns.iter().map(|column| Name::of(&column.name, &chars, dialect));
                let columns = columns.collect::<Option<Vec<Name>>>().filter(|columns| !columns.is_empty());
                (Some(&create.name), true, false, vec![(Some(query), Columns::Named(Ok(columns)))])
            }
            Expression::Insert(insert) => {
                let query = insert.query.clone().filter(|_| !insert.by_name).ok_or_else(not_a_write)?;
                let columns = Columns::Listed(insert.columns.clone());
                (Some(&insert.table), false, false, vec![(Some(with(query, insert.with.clone())), columns)])
            }
            Expression::Update(update) => {
                // T-SQL's `UPDATE a ... FROM t AS a` names as its target the source that `a`
                // names; any other target is added to the sources.
                let known_as = |table: &TableRef| Name::of(known_by(table), &chars, dialect);
                let froms = update.from_clause.iter().flat_map(|from| &from.expressions);
                let named = froms.clone().find_map(|source| match source {
                    Expression::Table(table) if known_as(table) == known_as(&update.table) => Some(&**table),
                    _ => None,
                });
                let added = named.is_none().then(|| Expression::Table(Box::new(update.table.clone())));
                // polyglot gives every target as an expression, in `assignments`, once any is
                // qualified.
                let assignments =
                    update.assignments.iter().map(|pair| Some((assigned(&pair.left)?, pair.right.clone())));
                let pairs = update.set.iter().map(|(column, value)| Some((column, value.clone()))).chain(assignments);
                let pairs = pairs.collect::<Option<Vec<_>>>().ok_or_else(not_a_write)?;
                let (set, values): (Vec<&Identifier>, Vec<Expression>) = pairs.into_iter().unzip();
                let condition = update.where_clause.as_ref().map(|filter| filter.this.clone());
                let sources = added.into_iter().chain(froms.cloned()).collect();
                let piece = synthetic(values, sources, update.from_joins.clone(), condition, update.with.clone());
                let columns = Columns::Listed(set.into_iter().cloned().collect());
                (Some(named.unwrap_or(&update.table)), false, true, vec![(Some(piece), columns)])
            }
            Expression::Delete(delete) => {
                let alias = delete.alias.clone().or_else(|| delete.table.alias.clone());
                let sources =
                    std::iter::once(TableRef { alias, ..delete.table.clone() }).chain(delete.using.iter().cloned());
                let sources = sources.map(|source| Expression::Table(Box::new(source))).collect();
                let condition = delete.where_clause.as_ref().map(|filter| filter.this.clone());
                let piece = synthetic(nulls, sources, delete.joins.clone(), condition, delete.with.clone());
                (Some(&delete.table), false, true, vec![(Some(piece), Columns::Listed(Vec::new()))])
            }
            Expression::Merge(merge) => {
                let Some(Expression::Table(table)) = get_merge_target(statement) else { return Err(not_a_write()) };
                let with = merge.with_.as_deref().and_then(|with| match with {
                    Expression::With(with) => Some((**with).clone()),
                    _ => None,
                });
                let sources = vec![(*merge.this).clone(), (*merge.using).clone()];
                let whens = whens(merge, &sources, with.as_ref(), &nulls).ok_or_else(not_a_write)?.into_iter();
                let whens = whens.map(|(piece, columns)| (Some(piece), columns));
                let on = synthetic(nulls, sources, Vec::new(), merge.on.as_deref().cloned(), with);
                let pieces = std::iter::once((Some(on), Columns::Listed(Vec::new()))).chain(whens);
                (Some(&**table), false, true, pieces.collect())
            }
            // `SELECT ... INTO` names its target in the `SELECT`, or in the left branch of a
            // set operation, and is traced as the query that it is.
            query @ (Expression::Select(_)
            | Expression::Union(_)
            | Expression::Intersect(_)
            | Expression::Except(_)
            | Expression::Subquery(_)) => {
                let into = query.dfs().filter_map(Expression::as_select).find_map(|select| select.into.as_ref());
                let into = into.map(|into| match &into.this {
                    Expression::Table(table) => Ok(&**table),
                    _ => Err(not_a_write()),
                });
                (into.transpose()?, true, false, vec![(None, Columns::Named(Ok(None)))])
            }
            _ => return Err(not_a_write()),
        };
        Ok(Reading { table, replaces, own, pieces })
    }

    /// The text of a piece of the statement `sql`, whose tree [`Write::read`] gives: the
    /// statement's own text for none, else the tree generated under the dialect; refused
    /// when it does not generate.
    pub fn text(tree: Option<&Expression>, sql: &str, dialect: Dialect) -> Result<String, Refusal> {
        let text = tree.map_or_else(|| Ok(sql.to_string()), |tree| generate(tree, dialect.polyglot()));
        text.map_err(|error| Refusal { reason: RefusalReason::Unparsed, detail: error.to_string() })
    }

    /// The query that `sql` holds, the outermost one when it is parenthesised, as the
    /// engine reads it; refused when it is not one statement, or not a query.
    pub fn query(sql: &str, dialect: Dialect) -> Result<Expression, Refusal> {
        let parsed = (tracing::trace_span!("parse_one").in_scope(|| parse_one(sql, dialect.polyglot())))
            .map_err(|error| Refusal { reason: RefusalReason::Unparsed, detail: error.to_string() })?;
        match parsed {
            Expression::Subquery(subquery) if subquery.alias.is_none() => Ok(subquery.this),
            query @ (Expression::Select(_)
            | Expression::Union(_)
            | Expression::Intersect(_)
            | Expression::Except(_)) => Ok(query),
            _ => Err(Refusal { reason: RefusalReason::NotAQuery, detail: "a statement, not a query".to_string() }),
        }
    }

    /// The relations that `query`, parsed from `sql`, whose scopes `all` lists, reads: its
    /// table references that name no CTE in scope, as the engine scopes them and as the
    /// dialect compares names, and those that Snowflake's `IDENTIFIER` names by its one
    /// string literal in a `FROM` or a join, ordered by their spelling.
    pub fn relations(all: &[(String, &Scope, Option<Name>)], sql: &Sql, query: &Expression) -> Vec<RelationName> {
        let mut relations: Vec<RelationName> =
            all.iter().flat_map(|(_, scope, _)| relations_of(scope, sql).map(|(_, relation)| relation)).collect();
        // The engine scopes `IDENTIFIER('<name>')` as a table that the SQL does not spell.
        let selects = query.dfs().filter_map(Expression::as_select);
        relations.extend(selects.flat_map(sources).filter_map(|(_, source)| {
            let Expression::Function(function) = (match source {
                Expression::Alias(alias) => &alias.this,
                source => source,
            }) else {
                return None;
            };
            let [Expression::Literal(literal)] = function.args.as_slice() else { return None };
            let Literal::String(text) = literal.as_ref() else { return None };
            function
                .name
                .eq_ignore_ascii_case("identifier")
                .then(|| RelationName::read(text, sql.dialect, sql.defaults).ok())?
        }));
        relations.sort_by_key(ToString::to_string);
        relations
    }

    /// The names of the output columns of `query`, parsed from `sql`, as [`named`] gives
    /// them, or `columns` onto which they map by position; refused when they are not as
    /// many as `columns`, or when one is unnamed, or two are named alike.
    pub fn outputs(sql: &Sql, query: &Expression, columns: Option<&[Name]>) -> Result<Outputs, Refusal> {
        let names = match named(query, &[], sql) {
            Ok(names) => names,
            Err(relation) => return Ok(Outputs::Unknown(relation)),
        };
        let names = match columns {
            Some(columns) if columns.len() == names.len() => columns.iter().cloned().map(Some).collect(),
            Some(columns) => {
                let detail = format!("{} output columns for {} columns", names.len(), columns.len());
                return Err(Refusal { reason: RefusalReason::Invalid, detail });
            }
            None => names,
        };
        if let Some(place) = names.iter().position(Option::is_none) {
            let detail = format!("output column {} has no name", place + 1);
            return Err(Refusal { reason: RefusalReason::UnnamedColumn, detail });
        }
        let names: Vec<Name> = names.into_iter().flatten().collect();
        if let Some(name) = repeated(&names) {
            let detail = format!("two output columns are named {name}");
            return Err(Refusal { reason: RefusalReason::DuplicateColumn, detail });
        }
        Ok(Outputs::Named(names))
    }

    /// Each subquery of the query whose scopes `all` lists, parsed from `sql`, that no
    /// subquery holds, by the scope path that the engine gives it, with its holder; none
    /// for one that the engine numbers otherwise, or that follows a `*` in its select
    /// list, where its place would count the `*` as one. The engine numbers the subqueries
    /// of a `SELECT` by its `collect_subqueries`: the fields that hold them, in the order
    /// of its struct, each walked by `walk_in_scope`, finding a `Subquery` with no alias,
    /// the query of `EXISTS` and of `IN`, and that of `ANY` and `ALL` twice, as a
    /// quantifier's and as a `Subquery`.
    pub fn holders(all: &[(String, &Scope, Option<Name>)], sql: &Sql) -> Vec<(String, Option<Holder>)> {
        // A branch that filters an `INTERSECT` or an `EXCEPT`, or a branch of one, decides
        // rows by its select list.
        let filtered = |path: &str| {
            let set = |prefix: &str, at| all.iter().any(|(parent, scope, _)| parent == prefix && filters(scope, at));
            scope_steps(path).any(|(prefix, kind, at)| kind == "branches" && set(prefix, at))
        };
        let mut found = Vec::new();
        for (path, scope, owner) in all {
            let Expression::Select(select) = query_of(scope) else { continue };
            if scope_steps(path).any(|(_, kind, _)| ["subqueries", "udtfs"].contains(&kind)) {
                continue;
            }
            // In the select list, the output column at its place or, in a CTE or a
            // derived table, the column that the list names there.
            let clause = |context| Some(Holder::Clause(context));
            let filtering = filtered(path);
            let star = select.expressions.iter().position(|expression| matches!(expression, Expression::Star(_)));
            let listed = select.expressions.iter().enumerate().map(|(at, expression)| {
                if filtering {
                    return (clause(ColumnUseContext::SetOperationFilter), expression);
                }
                let holder = owner.as_ref().map_or(Some(Holder::Output(at)), |owner| {
                    Some(Holder::Column(owner.clone(), name(expression, &sql.chars, sql.dialect)?))
                });
                (holder.filter(|_| star.is_none_or(|star| at < star)), expression)
            });
            let ons = select.joins.iter().flat_map(|join| join.on.iter().chain(&join.match_condition));
            let groups = select.group_by.iter().flat_map(|group| &group.expressions);
            let orders = select.order_by.iter().flat_map(|order| order.expressions.iter().map(|key| &key.this));
            let clauses = (listed.chain(ons.map(|on| (clause(ColumnUseContext::Join), on))))
                .chain(select.where_clause.iter().map(|filter| (clause(ColumnUseContext::Filter), &filter.this)))
                .chain(groups.map(|key| (clause(ColumnUseContext::Group), key)))
                .chain(select.having.iter().map(|having| (clause(ColumnUseContext::Having), &having.this)))
                .chain(select.qualify.iter().map(|qualify| (clause(ColumnUseContext::Qualify), &qualify.this)))
                .chain(orders.map(|key| (clause(ColumnUseContext::Order), key)));
            let held: Vec<(Option<Holder>, &Expression)> = clauses
                .flat_map(|(holder, clause)| {
                    let mut seen = HashSet::new();
                    let held = walk_in_scope(clause, false).filter_map(move |node| {
                        let (query, tuple) = match node {
                            Expression::Subquery(subquery) if subquery.alias.is_none() => (&subquery.this, false),
                            Expression::Exists(exists) => (&exists.this, false),
                            Expression::In(in_) => (in_.query.as_ref()?, matches!(in_.this, Expression::Tuple(_))),
                            Expression::Any(quantified) | Expression::All(quantified) => (&quantified.subquery, false),
                            _ => return None,
                        };
                        // A tuple's `IN` reads more columns of the subquery than the engine reports.
                        match &holder {
                            Some(Holder::Clause(context)) if tuple => Some((Some(Holder::Tuple(*context)), query)),
                            holder => Some((holder.clone(), query)),
                        }
                    });
                    held.filter(move |(_, query)| seen.insert(*query as *const Expression))
                })
                .collect();
            found.extend(all.iter().filter_map(|(subquery, Scope { expression, .. }, _)| {
                let (parent, kind, at) = scope_steps(subquery).last()?;
                let holder = held.get(at).and_then(|(holder, query)| holder.clone().filter(|_| *query == expression));
                ((parent, kind) == (path.as_str(), "subqueries")).then(|| (subquery.clone(), holder))
            }));
        }
        found
    }

    /// The keys that the joins of the query whose scopes `all` lists, parsed from `sql`,
    /// under `ctes`, those of its outermost `WITH`, merge in each of its `SELECT`s,
    /// selected bare, aliased or not, through a `*`, or read bare by an expression of its
    /// select list; none when a join merges a key among sources whose columns are
    /// unknown, where its keys are not told.
    pub fn keys(all: &[(String, &Scope, Option<Name>)], ctes: &[&Cte], sql: &Sql) -> Option<Vec<Key>> {
        let bare = |expression: &Expression| match expression {
            Expression::Column(column) if column.table.is_none() => Name::of(&column.name, &sql.chars, sql.dialect),
            _ => None,
        };
        let right = |join: &Join| match &join.this {
            Expression::Table(table) => RelationName::of(table, &sql.chars, sql.dialect, sql.defaults),
            _ => None,
        };
        let mut keys = Vec::new();
        for (path, scope, owner) in all {
            let Expression::Select(select) = query_of(scope) else { continue };
            if !select.joins.iter().any(merges_keys) {
                continue;
            }
            let placed = !scope_steps(path).any(|(_, kind, _)| ["subqueries", "udtfs", "branches"].contains(&kind));
            let columns = joined(select, ctes, sql).ok()?;
            // Each column of the list with each column of the sources that it reads bare, and
            // whether an expression around it computes the column.
            let listed = select.expressions.iter().flat_map(|expression| match expression {
                Expression::Star(star) if star.table.is_none() => {
                    columns.iter().map(|(column, _)| (column.clone(), column.clone(), false)).collect()
                }
                Expression::Alias(alias) => {
                    let named = name(expression, &sql.chars, sql.dialect);
                    let computed = bare(&alias.this).is_none();
                    let read = walk_in_scope(&alias.this, false).filter_map(bare);
                    read.filter_map(|read| Some((named.clone()?, read, computed))).collect()
                }
                column => name(column, &sql.chars, sql.dialect)
                    .zip(bare(column))
                    .map(|(named, read)| (named, read, false))
                    .into_iter()
                    .collect::<Vec<_>>(),
            });
            for (named, read, computed) in listed {
                let merged = columns.iter().filter(|(column, _)| *column == read).flat_map(|(_, joins)| joins);
                keys.extend(merged.map(|&at| {
                    let (join, right) = (select.joins[at].kind, right(&select.joins[at]));
                    Key {
                        owner: owner.clone(),
                        placed,
                        column: named.clone(),
                        read: read.clone(),
                        computed,
                        join,
                        right,
                    }
                }));
            }
        }
        Some(keys)
    }

    /// The clauses of the statement that `sql` holds, each its words and the offset of its
    /// first: outside parentheses and `CASE`, `WITH` as the statement's first word or after
    /// `AS`, `GROUP BY`, `ORDER BY`, a join from its first word to its `JOIN` or `APPLY`, and
    /// each word of [`CLAUSES`]. Words in strings and quoted names are none.
    pub fn clauses(sql: &str, dialect: Dialect) -> Vec<(String, usize)> {
        let tokens = dialect.tokens(sql).unwrap_or_default();
        let upper = upper_words(&tokens);
        let (mut depth, mut cases, mut found) = (0, 0, Vec::new());
        for (at, token) in tokens.iter().enumerate() {
            let (here, before) = (upper[at].as_str(), upper[..at].last().map_or("", String::as_str));
            depth += nesting(token);
            cases += i32::from(here == "CASE") - i32::from(here == "END" && cases > 0);
            let first = match here {
                "WITH" if at == 0 || before == "AS" => at,
                "BY" if before == "GROUP" || before == "ORDER" => at - 1,
                "JOIN" | "APPLY" => {
                    let joined =
                        (0..at).rev().take_while(|&earlier| JOINS.split(' ').any(|join| join == upper[earlier]));
                    joined.last().unwrap_or(at)
                }
                clause if CLAUSES.split(' ').any(|other| other == clause) => at,
                _ => continue,
            };
            if depth == 0 && cases == 0 {
                found.push((upper[first..=at].join(" "), tokens[first].span.start));
            }
        }
        found
    }
}

/// One reading of the query of a piece of a write, from the engine's scopes, built once:
/// the relations that it reads; whether a `SELECT` of it keeps rows by their order,
/// whether its outermost query does, and whether it holds an `INTERSECT` or an `EXCEPT`;
/// which CTEs of its outermost `WITH` that query reads, directly or through others of that
/// `WITH`; the holders of its subqueries; the keys that its joins merge, if their sides are
/// told; its steps, in the order of their places; its dialect; and, once
/// [`Reach::with_lineage`] gives them, the places of its output columns, the engine's
/// lineage of each, where the write needs it, and the scopes of the query prepared for
/// paths, where its answer gives them.
pub struct Reach {
    pub relations: Vec<RelationName>,
    limited: bool,
    outermost: bool,
    filtering: bool,
    read: Vec<usize>,
    pub order: Vec<usize>,
    holders: Vec<(String, Option<Holder>)>,
    keys: Option<Vec<Key>>,
    pub steps: Vec<Step>,
    dialect: Dialect,
    lineage: Vec<Option<LineageNode>>,
    scoped: Option<Scope>,
}

impl Reach {
    /// The reach of the clauses of `query`, parsed from `sql`, a piece's, before its output
    /// columns are known: its relations, as [`Write::relations`] finds them, the holders of
    /// its subqueries, as [`Write::holders`] finds them, and the keys that its joins merge
    /// against the catalog, as [`Write::keys`] finds them, all three from the one reading of
    /// its scopes. A CTE is matched by its name under the dialect. Its steps are read from
    /// `tree`, the piece's tree in the text of its statement, whose scopes are the piece's
    /// path for path, else from its own scopes: each scope but the root, a table function's
    /// and a branch that is itself a set operation, a CTE placed at its name, a derived table
    /// of `VALUES` with an alias as [`workaround::unplaced_values`] places it, any other step
    /// at the `SELECT` that opens it, the nearest before the first column, alias or relation
    /// name that its own scope, or its first branch's, writes, not inside parentheses that
    /// close before that name; each with its columns, as [`named`] gives them under the CTEs
    /// that its scope sees.
    pub fn of<'q>(sql: &Sql, query: &'q Expression, tree: Option<(&str, &Expression)>) -> Reach {
        let (chars, dialect, root) = (&sql.chars[..], sql.dialect, build_scope(query));
        let all = scopes(&root, chars, dialect);
        // A piece without a step has no scope but its root: its statement is neither scoped
        // nor tokenized for steps.
        let tree = tree.filter(|_| all.len() > 1);
        let tree = tree.map(|(text, tree)| (Sql::of(text, sql.catalog, dialect, sql.defaults), build_scope(tree)));
        let statement = tree.as_ref().map_or(sql, |(statement, _)| statement);
        let tokens = LazyCell::new(|| dialect.tokens(&String::from_iter(&statement.chars)).unwrap_or_default());
        let starts = Place::starts(&statement.chars);
        // The `SELECT` that opens the scope whose first name is at `offset`.
        let opens = |offset: usize| {
            let mut depth = 0;
            let before = tokens[..tokens.partition_point(|token| token.span.start < offset)].iter().rev();
            let mut found = before.filter(|token| {
                depth += nesting(token);
                depth >= 0 && token.token_type == TokenType::Select
            });
            found.next().map(|token| token.span.start)
        };
        let stated = tree.as_ref().map(|(statement, root)| scopes(root, &statement.chars, dialect));
        let listed = stated.unwrap_or_else(|| all.clone());
        let step = |(path, scope, owner): (String, &Scope, Option<Name>)| {
            let kinds =
                [("ctes", "cte"), ("derived", "derived_table"), ("subqueries", "subquery"), ("branches", "branch")];
            // A branch that is itself a set operation, as `a union b union c` holds `a union b`,
            // is no step: its own branches are.
            let (_, kind) = (kinds.into_iter())
                .find(|(scoped, _)| Some(*scoped) == scope_steps(&path).last().map(|step| step.1))
                .filter(|(_, kind)| *kind != "branch" || scope.union_scopes.is_empty())?;
            let first = std::iter::successors(Some(scope), |scope| scope.union_scopes.first()).last()?;
            let written = match query_of(first) {
                Expression::Subquery(subquery) => &subquery.this,
                query => query,
            };
            let at = if kind == "cte" {
                first_name(&scope.expression)
            } else {
                workaround::unplaced_values(&listed, &path, &tokens).or(first_name(written).and_then(opens))
            };
            let name = owner.filter(|_| ["cte", "derived_table"].contains(&kind));
            let columns = named(query_of(scope), &ctes_in_scope(scope).collect::<Vec<_>>(), statement);
            let (place, columns) = (at.map(|at| Place::at(&starts, at).to_string()), columns.unwrap_or_default());
            Some(Step { kind, name, place, at, scope: path, columns })
        };
        let steps = Step::merged(listed.iter().cloned().filter_map(step).collect());
        let relations = Write::relations(&all, sql, query);
        let limited = |select: &Select| {
            select.limit.is_some() || select.offset.is_some() || select.fetch.is_some() || select.top.is_some()
        };
        let (with, outermost) = match query {
            Expression::Select(select) => (select.with.as_ref(), limited(select)),
            Expression::Union(set) => (set.with.as_ref(), set.limit.is_some() || set.offset.is_some()),
            Expression::Intersect(set) => (set.with.as_ref(), set.limit.is_some() || set.offset.is_some()),
            Expression::Except(set) => (set.with.as_ref(), set.limit.is_some() || set.offset.is_some()),
            _ => (None, false),
        };
        // The CTEs of the outermost `WITH`, in its order, which the engine's scopes number.
        let ctes: Vec<&Cte> = with.iter().flat_map(|with| &with.ctes).collect();
        let holders = Write::holders(&all, sql);
        let keys = Write::keys(&all, &ctes, sql);
        let filtering = query.dfs().any(|node| matches!(node, Expression::Intersect(_) | Expression::Except(_)));
        let named = |tree: &'q Expression| -> Vec<&'q TableRef> {
            let one_part = |node: &'q Expression| match node {
                Expression::Table(table) if table.schema.is_none() && table.catalog.is_none() => Some(&**table),
                _ => None,
            };
            tree.dfs().filter_map(one_part).collect()
        };
        // What the outermost query reads outside its CTEs' bodies, then what each CTE
        // that it reads reads.
        let mut pending = named(query);
        for name in ctes.iter().flat_map(|cte| named(&cte.this)) {
            if let Some(at) = pending.iter().position(|other| Name::same(&other.name, &name.name, chars, dialect)) {
                pending.swap_remove(at);
            }
        }
        let mut read = Vec::new();
        while let Some(name) = pending.pop() {
            let cte = ctes.iter().position(|cte| names_cte(name, &cte.alias, chars, dialect));
            if let Some(at) = cte.filter(|at| !read.contains(at)) {
                read.push(at);
                pending.extend(named(&ctes[at].this));
            }
        }
        let limited = query.dfs().any(|node| matches!(node, Expression::Select(select) if limited(select)));
        let (order, lineage, limited, scoped) = (Vec::new(), Vec::new(), limited || outermost, None);
        Reach { relations, limited, outermost, filtering, read, order, holders, keys, steps, dialect, lineage, scoped }
    }

    /// This reach with the places of the output columns, whose projections `order`
    /// gives, and the engine's lineage of each against `schema`, read from the text that
    /// the engine reads for `sql`, the piece's; none where the engine gives none; for a
    /// query that holds an `INTERSECT` or an `EXCEPT`, a key that a join merges, or a
    /// subquery in a CTE's or a derived table's select list, as its holders say, and for
    /// no other. With `paths`, the piece's query, where its answer gives paths, and where
    /// it has a step: the scopes of the query that the engine reads, the piece's where that
    /// text is `sql`, prepared once as the engine prepares a query for its lineage, its
    /// branches in parentheses read without them, which the engine would wrap in a derived
    /// table of its own; none where the preparation fails.
    pub fn with_lineage(
        mut self,
        sql: &str,
        paths: Option<&Expression>,
        order: &[usize],
        schema: &ValidationSchema,
        dialect: Dialect,
    ) -> Reach {
        self.order = order.to_vec();
        let held = self.holders.iter().any(|(_, holder)| matches!(holder, Some(Holder::Column(..))));
        let gated = self.filtering || held || self.keys.as_ref().is_some_and(|keys| !keys.is_empty());
        let paths = paths.filter(|_| !self.steps.is_empty());
        if !gated && paths.is_none() {
            return self;
        }
        let (text, polyglot) = (dialect.polyglot_text(sql), dialect.polyglot());
        let schema = mapping_schema_from_validation_schema_with_dialect(schema, polyglot);
        let read = (gated || text != sql).then(|| Write::query(&text, dialect).ok()).flatten();
        let bare = |branch: &mut Expression| match branch {
            Expression::Subquery(subquery) if subquery.alias.is_none() => {
                *branch = std::mem::replace(&mut subquery.this, Expression::Null(Null));
            }
            _ => {}
        };
        let unwrapped = |mut node: Expression| {
            match &mut node {
                Expression::Union(set) => [&mut set.left, &mut set.right].map(bare),
                Expression::Intersect(set) => [&mut set.left, &mut set.right].map(bare),
                Expression::Except(set) => [&mut set.left, &mut set.right].map(bare),
                _ => [(), ()],
            };
            Ok(node)
        };
        // Unaliased tables kept, unaliased subqueries aliased, set operations kept.
        let tables = QualifyTablesOptions::new().with_alias_unaliased_tables(false);
        let tables = tables.with_normalize_set_operation_subqueries(false).with_dialect(polyglot);
        let columns = QualifyColumnsOptions::new().with_allow_partial(true).with_dialect(polyglot);
        let prepared = paths.and_then(|query| if text == sql { Some(query) } else { read.as_ref() });
        self.scoped = prepared.and_then(|query| {
            let query = transform_all(query.clone(), &unwrapped).ok()?;
            let query = tracing::trace_span!("qualify_tables").in_scope(|| qualify_tables(query, &tables));
            let mut query =
                tracing::trace_span!("qualify_columns").in_scope(|| qualify_columns(query, &schema, &columns)).ok()?;
            tracing::trace_span!("expand_cte_stars").in_scope(|| expand_cte_stars(&mut query, Some(&schema)));
            Some(build_scope(&query))
        });
        let lineage = |place| {
            tracing::trace_span!("lineage_at_with_schema")
                .in_scope(|| lineage_at_with_schema(place, read.as_ref()?, Some(&schema), Some(polyglot), false).ok())
        };
        // The engine's lineage only where the rules take it.
        self.lineage = order.iter().filter(|_| gated).map(|&at| lineage(at)).collect();
        self
    }

    /// The places of the output columns whose rows a use of `context` in the scope at
    /// `path` decides; none when where it reaches cannot be placed. A clause reaches
    /// every output column from the outermost query, its derived tables and its
    /// branches, and from a CTE of its outermost `WITH` that it reads; not from a table
    /// function or another CTE, nor when a tuple's `IN` in it leaves out columns that it
    /// reads. A use in a subquery reaches what the subquery's holder does.
    pub fn rows(&self, path: &str, context: ColumnUseContext) -> Option<Vec<usize>> {
        let tuple = |(subquery, holder): &(String, Option<Holder>)| {
            scope_steps(subquery).last().is_some_and(|(parent, ..)| parent == path)
                && matches!(holder, Some(Holder::Tuple(tuple)) if *tuple == context)
        };
        // A step of a CTE that the outermost query reads first, then of derived tables and branches.
        let placed = !self.holders.iter().any(tuple)
            && scope_steps(path).enumerate().all(|(at, step)| match step {
                (_, "ctes", cte) => at == 0 && self.read.contains(&cte),
                (_, kind, _) => ["derived", "branches"].contains(&kind),
            });
        // What a subquery at the path `subquery`, in the scope at `parent`, reaches: what a
        // use of its clause there does; the output column at its place in the select list
        // of the outermost query or a branch; the output columns whose lineage passes
        // through its column in the select list of a CTE or a derived table.
        let held = |step @ (parent, ..): (&str, &str, usize)| -> Option<Vec<usize>> {
            let (_, holder) = self.holders.iter().find(|(path, _)| scope_steps(path).last() == Some(step))?;
            match holder.as_ref()? {
                Holder::Clause(context) => self.rows(parent, *context),
                Holder::Tuple(_) => None,
                Holder::Output(place) => Some(vec![*place]),
                Holder::Column(source, column) => (0..self.order.len())
                    .map(|place| {
                        let mut nodes = self.lineage.get(place)?.as_ref()?.walk();
                        Some(nodes.any(|node| source.reported_as(&node.source_name) && column.reported_as(&node.name)))
                            .map(|passes| passes.then_some(place))
                    })
                    .collect::<Option<Vec<_>>>()
                    .map(|places| places.into_iter().flatten().collect()),
            }
        };
        match context {
            // The engine counts these in the upstream of the projection that holds them.
            ColumnUseContext::WindowPartition
            | ColumnUseContext::WindowOrder
            | ColumnUseContext::WindowFrame
            | ColumnUseContext::AggregateOrder => Some(Vec::new()),
            ColumnUseContext::Order if !self.limited => Some(Vec::new()),
            ColumnUseContext::Order => (self.outermost && path == "root").then(|| (0..self.order.len()).collect()),
            _ => match scope_steps(path).find(|(_, kind, _)| *kind == "subqueries") {
                Some(step) => held(step),
                None => placed.then(|| (0..self.order.len()).collect()),
            },
        }
    }

    /// The kind with which a projection's reference of `kind`, from `parent`, reaches the
    /// output column at `place`, by the engine's lineage of that column where the write
    /// needs it: the weaker of its own and that of its path, rows through the filtering
    /// branch of an `INTERSECT` or an `EXCEPT`. For a key that a join merges, in the
    /// outermost `SELECT` or the CTE or derived table whose step the lineage names, the
    /// path gives the kind of the side that it comes through, and its steps' own
    /// expressions stand for the reference's kind, which the engine takes from the merge's
    /// `COALESCE`. None where the lineage does not say, such as for a key merged across
    /// more than two sources, or whose right side the lineage does not tell from its left.
    pub fn kind(&self, place: usize, parent: &End, kind: Kind, catalog: &Catalog) -> Option<Kind> {
        let keys = self.keys.as_ref()?;
        let Some(step) = self.lineage.get(place) else { return Some(kind) };
        let step = step.as_ref()?;
        let leaf = |node: &LineageNode| match (&node.source_kind, &node.expression) {
            (SourceKind::Table, Expression::Column(column)) => {
                End::of(&node.source_name, &column.name.name, &self.relations, catalog).ok().flatten()
            }
            _ => None,
        };
        // The kinds of the left and right sides of the key merged into the column of
        // `node`, with the right's relation or CTE: the outermost `SELECT`'s, at the root,
        // or those of the CTE or derived table that its step names; none for no key, and
        // none at all where the lineage does not tell the sides, nor which step is the
        // merge of a key in a branch or a subquery, which any step of its name may be.
        // The column that a step stands for: a leaf's, or that of a CTE or derived table.
        let stands = |next: &LineageNode| match &next.expression {
            Expression::Column(column) => column.name.name.clone(),
            _ => next.name.clone(),
        };
        let sides = |node: &LineageNode, root: bool| {
            let step = matches!(node.source_kind, SourceKind::Cte | SourceKind::DerivedTable);
            let owns = |key: &&Key| match &key.owner {
                _ if !key.placed => true,
                None => root,
                Some(owner) => step && owner.reported_as(&node.source_name),
            };
            // A key that the lineage gives one side of, as an outer join's, is that side's column.
            let both =
                |key: &&Key| node.downstream.iter().filter(|next| key.read.reported_as(&stands(next))).count() > 1;
            let merged: Vec<&Key> =
                keys.iter().filter(owns).filter(|key| key.column.reported_as(&node.name)).filter(both).collect();
            let names = |key: &Key, right: &RelationName| {
                let sides = node.downstream.iter().filter(|next| key.read.reported_as(&stands(next)));
                sides.filter(|next| right.reported_as(&next.source_name)).count()
            };
            match merged.as_slice() {
                [] => Some(None),
                [key @ Key { placed: true, right: Some(right), .. }] if names(key, right) == 1 => {
                    Some(Some((Kind::sides(key.join)?, right, *key)))
                }
                _ => None,
            }
        };
        // Each step with the kind that its path gives, if any, the kind of the steps' own
        // expressions down to it, and whether the path crosses a merge.
        let mut pending = vec![(step, None, Kind::Copy, false, true)];
        let mut reached = Vec::new();
        while let Some((node, through, own, crossed, root)) = pending.pop() {
            let filtering =
                node.set_branch.filter(|branch| branch.ordinal == 1 && branch.operator != SetOperator::Union);
            let through = through.max(filtering.map(|_| Kind::Rows));
            let sides = sides(node, root)?;
            // A merge's own expression holds its `COALESCE`, which its sides' kinds replace;
            // an expression around the key derives.
            let own = sides.map_or(own.max(expressed(&node.expression)), |(_, _, key)| {
                if key.computed { own.max(Kind::Derive) } else { own }
            });
            if leaf(node).as_ref() == Some(parent) {
                let reference = if crossed { own } else { kind };
                reached.push(through.map_or(reference, |through| through.max(reference)));
            }
            // A merge's sides are the steps that stand for its key.
            pending.extend(node.downstream.iter().map(|next| {
                let side = sides
                    .filter(|(_, _, key)| key.read.reported_as(&stands(next)))
                    .map(|((left, right), joined, _)| if joined.reported_as(&next.source_name) { right } else { left });
                (next, through.max(side), own, crossed || side.is_some(), false)
            }));
        }
        Some(reached.into_iter().min().unwrap_or(kind))
    }

    /// The paths through which `parent`, which a reference of the engine reads, reaches the
    /// output column at `place`, from the scopes of the query prepared for paths: for a
    /// projection's reference, each route down from that output column, through the
    /// columns that each select item reads, the first column of a scalar subquery in it,
    /// and a set operation's branches at its position, to the parent; each path the hops
    /// of its route from the parent, one per column of a step, of the kind with which the
    /// column is reached: its item's own, as [`expressed`] reads it, rows from the branch
    /// that filters an `INTERSECT` or an `EXCEPT`, else copy, or the strongest of those
    /// through a scope below it that is no step. For a use's reference, `used`
    /// gives the path of its clause's scope and the offset of the reference: each route down
    /// from the column that the clause writes there, or, with no offset, from the first
    /// column of each subquery that the scope holds; then, where the scope is a step, a hop
    /// `rows` to each of its columns through which the output column's value comes, and the
    /// rest of that route, else to the step's rows, then those of the scope whose clause
    /// holds a subquery, in turn. A route visits a column once, and one through no step is
    /// no path. No path where the query has no step; none where the preparation failed, no
    /// column is at the reference's offset, no route reaches the parent, or one search
    /// follows more than [`ROUTES`] reads, each from a column to what it reads, once however
    /// often its item reads it, or the reference gives more than [`ROUTES`] paths.
    pub fn paths(&self, place: usize, parent: &End, used: Option<(&str, Option<usize>)>, catalog: &Catalog) -> Paths {
        // A query is prepared for paths only where it has a step.
        let Some(root) = self.scoped.as_ref() else { return self.steps.is_empty().then(Vec::new) };
        // The prepared query's text is not kept: its scopes are known by their paths alone.
        let all = scopes(root, &[], self.dialect);
        let scope = |path: &str| all.iter().find(|(other, ..)| other == path).map(|(_, scope, _)| *scope);
        let step = |path: &str| self.steps.iter().position(|step| step.scope == path);
        let column = |step: usize, at: usize| self.steps[step].columns.get(at).cloned().flatten();
        // What `column` of the scope at `path` reads, through the source that qualifies it
        // there or in a scope that holds it: a scope's column, by its path and its position,
        // or whether it is the parent, its position by the names of the step that the scope is.
        let resolve = |path: &str, column: &Column| -> Result<(String, usize), bool> {
            let (source, column) = (&column.table.as_ref().ok_or(false)?.name, &column.name.name);
            let mut holders = std::iter::successors(Some(path), |path| Some(path.rsplit_once('.')?.0));
            let read = holders.find_map(|holder| scope(holder)?.sources.get(source)).ok_or(false)?;
            let body = match &read.expression {
                Expression::Table(table) if read.kind == SourceKind::Table => {
                    let parts = [&table.catalog, &table.schema].into_iter().flatten().chain([&table.name]);
                    let relation = parts.map(|part| part.name.as_str()).collect::<Vec<_>>().join(".");
                    let end = End::of(&relation, column, &self.relations, catalog).ok().flatten();
                    return Err(end.as_ref() == Some(parent));
                }
                Expression::Subquery(subquery) => &subquery.this,
                body => body,
            };
            let (path, ..) = all.iter().find(|(_, scope, _)| same(&scope.expression, body)).ok_or(false)?;
            let columns = step(path).map(|step| &self.steps[step].columns).ok_or(false)?;
            let at = columns.iter().position(|named| named.as_ref().is_some_and(|named| named.reported_as(column)));
            at.map(|at| (path.clone(), at)).ok_or(false)
        };
        // What the column at `at` of the scope at `path` reads, each with the kind with
        // which it gives the column, once however often its item reads it.
        let reads = |path: &str, at: usize| {
            let Some(found) = scope(path) else { return BTreeSet::new() };
            let Expression::Select(select) = query_of(found) else {
                let kind = |branch| if filters(found, branch) { Kind::Rows } else { Kind::Copy };
                let branches = (0..found.union_scopes.len()).map(|at| format!("{path}.branches[{at}]"));
                return branches.enumerate().map(|(branch, path)| (Ok((path, at)), kind(branch))).collect();
            };
            let Some(item) = select.expressions.get(at) else { return BTreeSet::new() };
            let read = walk_in_scope(item, false).filter_map(|node| match node {
                Expression::Column(column) => Some(resolve(path, column)),
                Expression::Subquery(subquery) => {
                    let at = found.subquery_scopes.iter().position(|scope| same(&scope.expression, &subquery.this))?;
                    Some(Ok((format!("{path}.subqueries[{at}]"), 0)))
                }
                _ => None,
            });
            read.map(|read| (read, expressed(item))).collect::<BTreeSet<_>>()
        };
        // Each route from what `from` reads, a column or the parent, to the parent, or,
        // `within` the path of a scope, to one of its columns: its hops from the parent's
        // side, and the position of the column reached; none past [`ROUTES`] reads, each
        // from a column to one that it reads.
        let routes = |from: Result<(String, usize), bool>, within: Option<&str>| {
            let (mut pending, mut found) = (vec![(from, Vec::new(), Vec::new())], Vec::new());
            for _ in 0..ROUTES {
                let Some((read, hops, mut seen)) = pending.pop() else { return Some(found) };
                match read {
                    Ok((path, at)) if within == Some(path.as_str()) => found.push((hops, at)),
                    Ok((path, at)) if !seen.contains(&(path.clone(), at)) => {
                        seen.push((path.clone(), at));
                        for (read, kind) in reads(&path, at) {
                            let mut hops: Vec<Hop> = hops.clone();
                            hops.splice(0..0, step(&path).map(|step| Hop { step, column: column(step, at), kind }));
                            // A scope that is no step, a branch that is itself a set operation,
                            // gives its kind to the hop of the step that holds it.
                            hops.iter_mut().take(1).for_each(|hop| hop.kind = hop.kind.max(kind));
                            pending.push((read, hops, seen.clone()));
                        }
                    }
                    Err(true) if within.is_none() => found.push((hops, 0)),
                    _ => {}
                }
            }
            pending.is_empty().then_some(found)
        };
        let child = ("root".to_string(), self.order[place]);
        // The routes down from the output column, or from the column that a use's clause
        // writes, else from the first column of each subquery that its scope holds.
        let starts = match used {
            None => vec![Ok(child.clone())],
            Some((path, Some(at))) => {
                let written = root.expression.dfs().find_map(|node| match node {
                    Expression::Column(column) if first_name(node) == Some(at) => Some(column),
                    _ => None,
                });
                vec![resolve(path, written?)]
            }
            Some((path, None)) => {
                let subqueries = 0..scope(path).map_or(0, |scope| scope.subquery_scopes.len());
                subqueries.map(|at| Ok((format!("{path}.subqueries[{at}]"), 0))).collect()
            }
        };
        let below = starts.into_iter().map(|start| routes(start, None)).collect::<Option<Vec<_>>>()?.concat();
        // Then, where a use's scope is a step, `rows` to each of its columns through which
        // the output column's value comes, then the rest of that route; else to the step's
        // rows, and from a subquery's to those of the scope whose clause holds it, in turn.
        let holders = std::iter::successors(Some(used.map_or("root", |(path, _)| path)), |holder| {
            scope_steps(holder).last().filter(|(_, kind, _)| *kind == "subqueries").map(|(parent, ..)| parent)
        });
        let (mut tail, mut above) = (Vec::new(), None);
        for (holder, index) in holders.map_while(|holder| Some((holder, step(holder)?))) {
            let rows =
                |at: Option<usize>| Hop { step: index, column: at.and_then(|at| column(index, at)), kind: Kind::Rows };
            let reached = routes(Ok(child.clone()), Some(holder))?;
            if !reached.is_empty() {
                above = Some(reached.iter().map(|(up, at)| [&tail[..], &[rows(Some(*at))], up].concat()).collect());
                break;
            }
            tail.push(rows(None));
        }
        let above: Vec<Vec<Hop>> = above.unwrap_or_else(|| vec![tail]);
        let paths = below.iter().flat_map(|(down, _)| above.iter().map(move |up| [&down[..], up].concat()));
        (1..=ROUTES).contains(&(below.len() * above.len())).then(|| paths.filter(|path| !path.is_empty()).collect())
    }
}

/// The kind with which a step's own `expression` gives its column: copy for a column,
/// aliased or not, derive for anything else.
fn expressed(mut expression: &Expression) -> Kind {
    loop {
        expression = match expression {
            Expression::Alias(alias) => &alias.this,
            Expression::Paren(paren) => &paren.this,
            Expression::Column(_) => return Kind::Copy,
            _ => return Kind::Derive,
        };
    }
}

/// The offset of the first name, a column, a relation or an alias, a CTE's own included,
/// that `query` writes in its own scope; none where it writes none.
fn first_name(query: &Expression) -> Option<usize> {
    let names = walk_in_scope(query, false).filter_map(|node| match node {
        Expression::Cte(cte) => cte.alias.span,
        Expression::Column(column) => column.span.or(column.name.span),
        Expression::Table(table) => table.name.span,
        Expression::Alias(alias) => alias.alias.span,
        _ => None,
    });
    names.map(|span| span.start).min()
}

/// Whether the branch at `branch` of the set operation that is the scope `set` filters
/// its rows: the second of an `INTERSECT` or an `EXCEPT`.
fn filters(set: &Scope, branch: usize) -> bool {
    branch == 1 && matches!(query_of(set), Expression::Intersect(_) | Expression::Except(_))
}

/// Whether the queries `one` and `other`, of the engine's scopes, are one: equal, an
/// equality that leaves out where names are written, and with the first name of each of
/// their nodes at one place, which tells apart two queries written alike: two CTEs by
/// their names, two set operations by their branches'.
fn same(one: &Expression, other: &Expression) -> bool {
    one == other && one.dfs().zip(other.dfs()).all(|(one, other)| first_name(one) == first_name(other))
}

/// Every scope of `root`, the engine's scopes of a query, with its path as the engine
/// writes it without its steps `expressions[<n>]`, such as `root.ctes[0].subqueries[1]`,
/// and the name of the CTE or derived table that it is, or is a branch of.
pub fn scopes<'a>(root: &'a Scope, sql: &[char], dialect: Dialect) -> Vec<(String, &'a Scope, Option<Name>)> {
    let (mut pending, mut found) = (vec![("root".to_string(), root, None)], Vec::new());
    while let Some((path, scope, owner)) = pending.pop() {
        let kinds = [
            ("subqueries", &scope.subquery_scopes),
            ("derived", &scope.derived_table_scopes),
            ("ctes", &scope.cte_scopes),
            ("branches", &scope.union_scopes),
            ("udtfs", &scope.udtf_scopes),
        ];
        for (kind, children) in kinds {
            pending.extend(children.iter().enumerate().map(|(at, child)| {
                let owner = match (kind, &child.expression) {
                    ("ctes", Expression::Cte(cte)) => Name::of(&cte.alias, sql, dialect),
                    ("derived", _) => Step::alias(scope, at, sql, dialect),
                    ("branches", _) => owner.clone(),
                    _ => None,
                };
                (format!("{path}.{kind}[{at}]"), child, owner)
            }));
        }
        found.push((path, scope, owner));
    }
    found
}

/// The steps of `path`, a scope's path as [`scopes`] writes it, each its kind and its
/// index, after the path up to it.
pub fn scope_steps(path: &str) -> impl Iterator<Item = (&str, &str, usize)> {
    let steps = path.match_indices('.').map(move |(at, _)| (&path[..at], path[at + 1..].split(['[', ']'])));
    steps.filter_map(|(prefix, mut step)| Some((prefix, step.next()?, step.next()?.parse().ok()?)))
}

/// The columns of the sources of `select`, as [`named`] gives them, each with the places
/// of the joins that merge it: a key that a join's `USING` names, or that its `NATURAL`
/// finds on both its sides, once. A dialect whose `*` lists the merged keys first, as
/// Snowflake's, puts a join's keys first, in the order of its `USING` or, for `NATURAL`, of
/// its left side, then its left side's other columns, then its right side's; DuckDB keeps
/// each key at its first place, and T-SQL merges none.
fn joined<'a>(select: &'a Select, ctes: &[&'a Cte], sql: &Sql) -> Result<Vec<(Name, Vec<usize>)>, Option<String>> {
    let columns_of = |source| {
        let columns = source_columns(source, ctes, sql)?;
        columns.into_iter().collect::<Option<Vec<Name>>>().ok_or(None)
    };
    let mut columns = Vec::new();
    for (at, source) in starred(select) {
        let right = columns_of(source)?;
        let Some(at) = at else {
            columns.extend(right.into_iter().map(|column| (column, Vec::new())));
            continue;
        };
        let join = &select.joins[at];
        let using: Vec<Name> = join.using.iter().filter_map(|key| Name::of(key, &sql.chars, sql.dialect)).collect();
        let merges = |column: &Name| using.contains(column) || natural(join) && right.contains(column);
        for (column, joins) in &mut columns {
            if merges(column) {
                joins.push(at);
            }
        }
        let merged: Vec<&Name> =
            columns.iter().filter(|(_, joins)| joins.contains(&at)).map(|(column, _)| column).collect();
        let rest: Vec<Name> = right.iter().filter(|column| !merged.contains(column)).cloned().collect();
        columns.extend(rest.into_iter().map(|column| (column, Vec::new())));
        if sql.dialect.keys_first() {
            columns.sort_by_key(|(column, joins)| (!joins.contains(&at), using.iter().position(|key| key == column)));
        }
    }
    Ok(columns)
}

/// The names of the columns that `query` gives, `None` for one that it leaves unnamed;
/// or, when a `*` leaves them unknown, the relation that it reads, if any. A query gives
/// those of its outermost select list, or its left branch's, as [`listed`] names them; a
/// CTE among `ctes`, those in scope, gives its query's, and a relation of the catalog its
/// columns, as the catalog spells them. A CTE with a list of columns, or a source with
/// column aliases, leaves them unknown.
pub fn named<'a>(query: &'a Expression, ctes: &[&'a Cte], sql: &Sql) -> Result<Vec<Option<Name>>, Option<String>> {
    let (mut query, mut ctes) = (query, ctes.to_vec());
    loop {
        let (with, inner) = match query {
            Expression::Select(select) => {
                ctes.extend(select.with.iter().flat_map(|with| &with.ctes));
                return listed(select, &ctes, sql);
            }
            Expression::Union(set) => (&set.with, &set.left),
            Expression::Intersect(set) => (&set.with, &set.left),
            Expression::Except(set) => (&set.with, &set.left),
            Expression::Subquery(subquery) if subquery.column_aliases.is_empty() => (&None, &subquery.this),
            Expression::Table(table) if table.column_aliases.is_empty() => {
                let Some(at) = ctes.iter().rposition(|cte| names_cte(table, &cte.alias, &sql.chars, sql.dialect))
                else {
                    let relation = RelationName::of(table, &sql.chars, sql.dialect, sql.defaults).ok_or(None)?;
                    let (_, columns) = sql.catalog.get(&relation).ok_or_else(|| Some(relation.to_string()))?;
                    return Ok(columns.iter().cloned().map(Some).collect());
                };
                let cte: &Cte = Some(ctes[at]).filter(|cte| cte.columns.is_empty()).ok_or(None)?;
                ctes.truncate(at);
                (&None, &cte.this)
            }
            _ => return Err(None),
        };
        ctes.extend(with.iter().flat_map(|with| &with.ctes));
        query = inner;
    }
}

/// The columns of `source`, an item of a `FROM` or a join as [`sources`] gives it, under
/// `ctes`, read from `sql`: in Snowflake, a pivot's, those of what it reads but the columns
/// that its aggregate and its `FOR` read, then one for each value of its `IN`, as
/// [`Name::of_pivot_value`] names it; an unpivot's, those of what it reads but the columns
/// that its `IN` lists, then its name column and its value column, as Snowflake orders them.
/// Unknown for a pivot or an unpivot of another form, as one over another or with a list of
/// columns, for a value that names no column, and in any other dialect. Any other item's as
/// [`named`] gives them; `listed` names a qualified `*`'s by `named`, which a pivot's alias
/// never reaches.
pub fn source_columns(source: &Expression, ctes: &[&Cte], sql: &Sql) -> Result<Vec<Option<Name>>, Option<String>> {
    let column = |node: &Expression| name(node, &sql.chars, sql.dialect);
    let (removed, added): (Vec<Option<Name>>, Option<Vec<Name>>) = match (source, sql.dialect) {
        (Expression::Pivot(pivot), Dialect::Snowflake) => {
            let read = (&pivot.expressions[..], &pivot.fields[..], &pivot.alias_columns[..], &pivot.group, &pivot.this);
            let ([aggregate], [Expression::In(for_in)], [], None, Expression::Table(_) | Expression::Subquery(_)) =
                read
            else {
                return Err(None);
            };
            let of_value = |value| Name::of_pivot_value(value, aggregate, &sql.chars, sql.dialect);
            let removed = pivot.expressions.iter().chain([&for_in.this]).flat_map(Expression::dfs).filter_map(column);
            (removed.map(Some).collect(), for_in.expressions.iter().map(of_value).collect())
        }
        (Expression::Unpivot(unpivot), Dialect::Snowflake) => {
            let read = (&unpivot.alias_columns[..], &unpivot.this);
            let ([], Expression::Table(_) | Expression::Subquery(_)) = read else { return Err(None) };
            let name_column = Name::of(&unpivot.name_column, &sql.chars, sql.dialect);
            let added = [name_column, Name::of(&unpivot.value_column, &sql.chars, sql.dialect)];
            // An item of its `IN` is a column, which an alias after it does not rename.
            let removed = unpivot.columns.iter().filter_map(|item| item.dfs().find_map(column));
            (removed.map(Some).collect(), added.into_iter().collect())
        }
        (source, _) => return named(source, ctes, sql),
    };
    let mut columns = named(under_pivot(source), ctes, sql)?;
    columns.retain(|column| !removed.contains(column));
    columns.extend(added.ok_or(None)?.into_iter().map(Some));
    Ok(columns)
}

/// What a pivot or an unpivot reads, through a chain of them, which polyglot-sql scopes as one
/// derived table; any other expression itself.
fn under_pivot(expression: &Expression) -> &Expression {
    match expression {
        Expression::Pivot(pivot) => under_pivot(&pivot.this),
        Expression::Unpivot(unpivot) => under_pivot(&unpivot.this),
        expression => expression,
    }
}

/// The names of the columns of `select`'s list: an alias names its column, so does a
/// column, and a `*` gives those of the one source that its qualifier names, as [`named`]
/// gives them, or, unqualified, those of all its sources, as [`joined`] joins them, less
/// those that it excludes, as it renames them. Unknown when a `*` reaches an unnamed
/// column.
fn listed<'a>(select: &'a Select, ctes: &[&'a Cte], sql: &Sql) -> Result<Vec<Option<Name>>, Option<String>> {
    let mut names = Vec::new();
    for expression in &select.expressions {
        let Expression::Star(star) = expression else {
            names.push(name(expression, &sql.chars, sql.dialect));
            continue;
        };
        let mut columns = match &star.table {
            None => joined(select, ctes, sql)?.into_iter().map(|(column, _)| Some(column)).collect(),
            Some(qualifier) => {
                let called = |(_, source): &(Option<usize>, &Expression)| match source {
                    Expression::Table(table) => Name::same(known_by(table), qualifier, &sql.chars, sql.dialect),
                    Expression::Subquery(subquery) => subquery
                        .alias
                        .as_ref()
                        .is_some_and(|alias| Name::same(alias, qualifier, &sql.chars, sql.dialect)),
                    _ => false,
                };
                let (_, source) = starred(select).find(called).ok_or(None)?;
                named(source, ctes, sql)?
            }
        };
        if columns.iter().any(Option::is_none) {
            return Err(None);
        }
        let excluded: Vec<Option<Name>> =
            star.except.iter().flatten().map(|identifier| Name::of(identifier, &sql.chars, sql.dialect)).collect();
        columns.retain(|column| {
            !excluded.contains(column)
                && star.ilike.as_ref().is_none_or(|pattern| column.as_ref().is_some_and(|column| column.ilike(pattern)))
        });
        for (old, new) in star.rename.iter().flatten() {
            let old = Name::of(old, &sql.chars, sql.dialect);
            columns
                .iter_mut()
                .filter(|column| **column == old)
                .for_each(|column| *column = Name::of(new, &sql.chars, sql.dialect));
        }
        names.extend(columns);
    }
    Ok(names)
}

/// The sources of `select`: those of its `FROM`, then the table of each join, with the
/// join's place.
pub fn sources(select: &Select) -> impl Iterator<Item = (Option<usize>, &Expression)> {
    let froms = select.from.iter().flat_map(|from| &from.expressions).map(|source| (None, source));
    froms.chain(select.joins.iter().enumerate().map(|(at, join)| (Some(at), &join.this)))
}

/// The sources of `select` as a `*` over them reads them: as [`sources`] gives them, but for
/// a join that a pivot or an unpivot follows, which polyglot-sql keeps in the join with no
/// input, the last of them, whose columns are unknown.
fn starred(select: &Select) -> impl Iterator<Item = (Option<usize>, &Expression)> {
    sources(select).map(|(at, source)| (at, at.map_or(source, |at| select.joins[at].pivots.last().unwrap_or(source))))
}

/// The relations that `scope`, read from `sql`, reads, as the engine scopes them and as the
/// dialect compares names, each naming no CTE in scope, with a name: for its sources that are
/// tables, the one by which the scope knows them, as [`known_by`] gives it; for the table that
/// a pivot or an unpivot reads, through a chain of them, the table's own, which the scope does
/// not know where the pivot has an alias. A caller that matches the name against a qualifier,
/// as the workarounds of folding case do, may then take that table for one that the qualifier
/// names: a gap in place of an edge, never a wrong edge.
pub fn relations_of<'s>(scope: &'s Scope, sql: &'s Sql) -> impl Iterator<Item = (Name, RelationName)> {
    // The engine's scopes match a CTE's name ignoring ASCII case alone.
    let cte = |table: &TableRef| ctes_in_scope(scope).any(|cte| names_cte(table, &cte.alias, &sql.chars, sql.dialect));
    scope.sources.values().filter_map(move |source| match (&source.kind, under_pivot(&source.expression)) {
        (SourceKind::Table | SourceKind::DerivedTable, Expression::Table(table)) if !cte(table) => Some((
            Name::of(known_by(table), &sql.chars, sql.dialect)?,
            RelationName::of(table, &sql.chars, sql.dialect, sql.defaults)?,
        )),
        _ => None,
    })
}

/// The identifier by which `table` is known in its query: its alias, else its name.
pub fn known_by(table: &TableRef) -> &Identifier {
    table.alias.as_ref().unwrap_or(&table.name)
}

/// The CTEs that `scope` sees, its own and those of the scopes that hold it.
pub fn ctes_in_scope(scope: &Scope) -> impl Iterator<Item = &Cte> {
    scope.cte_sources.values().filter_map(|source| match &source.expression {
        Expression::Cte(cte) => Some(&**cte),
        _ => None,
    })
}

/// The query of `scope`, that of its CTE for a CTE's.
pub fn query_of(scope: &Scope) -> &Expression {
    match &scope.expression {
        Expression::Cte(cte) => &cte.this,
        query => query,
    }
}

/// Whether the select list of `select` holds a `*`, qualified or not.
pub fn star_listed(select: &Select) -> bool {
    select.expressions.iter().any(|item| matches!(item, Expression::Star(_)))
}

/// Whether a `SELECT` of `query`, at any level, holds a `*` over a join that merges keys.
pub fn holds_merged_star(query: &Expression) -> bool {
    query
        .dfs()
        .filter_map(Expression::as_select)
        .any(|select| select.joins.iter().any(merges_keys) && star_listed(select))
}

/// Whether `join` merges keys, by its `USING` or as `NATURAL`.
pub fn merges_keys(join: &Join) -> bool {
    !join.using.is_empty() || natural(join)
}

/// Whether `join` is `NATURAL`, which merges the columns that both its sides have.
pub fn natural(join: &Join) -> bool {
    matches!(join.kind, JoinKind::Natural | JoinKind::NaturalLeft | JoinKind::NaturalRight | JoinKind::NaturalFull)
}

/// The name of a select list's `expression`, parsed from `sql`: its alias, or a column's
/// own name; none for any other expression, which the engine would name.
fn name(expression: &Expression, sql: &[char], dialect: Dialect) -> Option<Name> {
    match expression {
        Expression::Alias(alias) => Name::of(&alias.alias, sql, dialect),
        Expression::Column(column) => Name::of(&column.name, sql, dialect),
        _ => None,
    }
}

/// The target's columns that `identifiers`, parsed from `sql`, name, as `known`, the
/// target's columns, spells them, or as `sql` does when the target is unknown or lacks
/// one; or, for no identifier, every column of the target, unknown with it. Refused when
/// one does not read as a name, or is named twice.
fn columns<'a>(
    identifiers: impl IntoIterator<Item = &'a Identifier>,
    known: Option<&[Name]>,
    sql: &[char],
    dialect: Dialect,
) -> Result<Option<Vec<Name>>, Refusal> {
    let refused = |detail: String| Refusal { reason: RefusalReason::Invalid, detail };
    let named = identifiers.into_iter().map(|identifier| Name::of(identifier, sql, dialect));
    let unread = || refused("a column of its list does not read as a name".to_string());
    let named = named.collect::<Option<Vec<Name>>>().ok_or_else(unread)?;
    if let Some(name) = repeated(&named) {
        return Err(refused(format!("the statement names {name} twice")));
    }
    if named.is_empty() {
        return Ok(known.map(<[Name]>::to_vec));
    }
    let Some(known) = known else { return Ok(Some(named)) };
    let found = named.into_iter().map(|name| known.iter().find(|column| **column == name).cloned().unwrap_or(name));
    Ok(Some(found.collect()))
}

/// The names of `columns`, the column list of the view `view`, read from the tokens of
/// `sql` that follow its name, since the parser keeps neither their spans nor their
/// quotes: the token that opens each item of the list; none for no list.
fn view_columns(
    columns: &[ViewColumn],
    view: &TableRef,
    sql: &str,
    dialect: Dialect,
) -> Result<Option<Vec<Name>>, Refusal> {
    let refused = |detail: String| Refusal { reason: RefusalReason::Invalid, detail };
    if columns.is_empty() {
        return Ok(None);
    }
    let tokens = dialect.tokens(sql).map_err(|error| refused(error.to_string()))?;
    let chars: Vec<char> = sql.chars().collect();
    let after = view.name.span.map_or(0, |span| span.end);
    let (mut depth, mut opens, mut names) = (0, false, Vec::new());
    for token in tokens.iter().filter(|token| token.span.start >= after) {
        depth += nesting(token);
        if depth == 0 && token.token_type == TokenType::RParen {
            break;
        }
        if opens && nesting(token) == 0 {
            let quoted = token.token_type == TokenType::QuotedIdentifier;
            let span = Some(token.span);
            let identifier = Identifier { name: token.text.clone(), quoted, trailing_comments: Vec::new(), span };
            names.push(Name::of(&identifier, &chars, dialect).ok_or_else(|| refused(token.text.clone()))?);
        }
        opens = depth == 1 && matches!(token.token_type, TokenType::LParen | TokenType::Comma);
    }
    Ok(Some(names))
}

/// The `SELECT` of each `WHEN` clause of `merge`, its values over `sources`, under `with`,
/// where its condition holds, with the columns that its `UPDATE SET` or its `INSERT` lists;
/// none for an `INSERT` without a list, whose values follow the target's columns, or for a
/// `DELETE`, whose values are `nulls`, one for each column of the target. An action of
/// another form, such as `UPDATE SET *` or `INSERT *`, whose columns would be the target's
/// by name, is `nulls` over its sources, its columns refused. None when a clause names a
/// target that is not a column.
fn whens(
    merge: &Merge,
    sources: &[Expression],
    with: Option<&With>,
    nulls: &[Expression],
) -> Option<Vec<(Expression, Columns)>> {
    let clauses = merge.whens.iter().flat_map(|whens| match whens.as_ref() {
        Expression::Whens(whens) => whens.expressions.as_slice(),
        _ => &[],
    });
    let mut pieces = Vec::new();
    for clause in clauses {
        let Expression::When(when) = clause else { continue };
        // polyglot gives an action as a tuple of its keyword and its lists, a `DELETE` as its
        // keyword alone.
        let (values, columns) = match when.then.as_ref() {
            Expression::Tuple(action) => match action.expressions.as_slice() {
                [Expression::Var(keyword), Expression::Tuple(set)] if keyword.this.eq_ignore_ascii_case("update") => {
                    let pairs = set.expressions.iter().map(|pair| match pair {
                        Expression::Eq(pair) => Some((pair.right.clone(), assigned(&pair.left)?.clone())),
                        _ => None,
                    });
                    let (values, named) = pairs.collect::<Option<Vec<_>>>()?.into_iter().unzip();
                    (values, Columns::Listed(named))
                }
                [_, Expression::Tuple(named), Expression::Tuple(values)] => {
                    let named = named.expressions.iter().map(|item| assigned(item).cloned());
                    (values.expressions.clone(), Columns::Listed(named.collect::<Option<_>>()?))
                }
                [_, Expression::Tuple(values)] => (values.expressions.clone(), Columns::Listed(Vec::new())),
                _ => {
                    let detail = "a MERGE action of a form that the tool does not read".to_string();
                    (nulls.to_vec(), Columns::Named(Err(Refusal { reason: RefusalReason::NotAQuery, detail })))
                }
            },
            _ => (nulls.to_vec(), Columns::Listed(Vec::new())),
        };
        let piece = synthetic(values, sources.to_vec(), Vec::new(), when.condition.as_deref().cloned(), with.cloned());
        pieces.push((piece, columns));
    }
    Some(pieces)
}

/// The column that `expression`, the target of an assignment or an item of a column list,
/// names, by its last part; none for any other expression, such as a tuple.
fn assigned(expression: &Expression) -> Option<&Identifier> {
    match expression {
        Expression::Identifier(identifier) => Some(identifier),
        Expression::Column(column) => Some(&column.name),
        _ => None,
    }
}

/// The synthetic `SELECT` of a piece of an `UPDATE`, a `DELETE` or a `MERGE`: `values`
/// over `sources` and `joins`, where `condition` holds, under the statement's `with`.
fn synthetic(
    values: Vec<Expression>,
    sources: Vec<Expression>,
    joins: Vec<Join>,
    condition: Option<Expression>,
    with: Option<With>,
) -> Expression {
    let mut select = Select::new();
    (select.expressions, select.joins, select.with) = (values, joins, with);
    select.from = Some(From { expressions: sources });
    select.where_clause = condition.map(|this| Where { this });
    Expression::Select(Box::new(select))
}

/// `query` under `with`, the `WITH` that its statement writes before it, unless it has
/// its own.
fn with(mut query: Expression, with: Option<With>) -> Expression {
    match &mut query {
        Expression::Select(select) => select.with = select.with.take().or(with),
        Expression::Union(set) => set.with = set.with.take().or(with),
        Expression::Intersect(set) => set.with = set.with.take().or(with),
        Expression::Except(set) => set.with = set.with.take().or(with),
        _ => {}
    }
    query
}

/// How far `token` moves the depth of parentheses: in at `(`, out at `)`.
pub fn nesting(token: &Token) -> i32 {
    i32::from(token.token_type == TokenType::LParen) - i32::from(token.token_type == TokenType::RParen)
}

/// The text of `token` as a word of SQL; none for a quoted name, a string or a national
/// string, whose text is no word.
pub fn word(token: &Token) -> Option<&str> {
    let quoted = [TokenType::QuotedIdentifier, TokenType::String, TokenType::NationalString];
    (!quoted.contains(&token.token_type)).then_some(token.text.as_str())
}

/// Each of `tokens` as a word of SQL in upper case, `""` for a quoted name or a string,
/// which [`word`] reads as none.
pub fn upper_words(tokens: &[Token]) -> Vec<String> {
    tokens.iter().map(word).map(Option::unwrap_or_default).map(str::to_uppercase).collect()
}

/// Each of `tokens`' depth outside its own parentheses: a `(` and its `)` at the depth
/// around them.
pub fn nestings(tokens: &[Token]) -> Vec<i32> {
    let mut depth = 0;
    let depths = tokens.iter().map(|token| {
        let before = depth;
        depth += nesting(token);
        before.min(depth)
    });
    depths.collect()
}
