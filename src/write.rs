// SPDX-License-Identifier: EUPL-1.2
//! A write as the request gives it: the pieces that its statement is read into, and the
//! query of each, the relations it reads, and the names of its output columns.

use std::cell::LazyCell;
use std::collections::BTreeSet;

use polyglot_sql::expressions::{
    AlterViewAction, Column, Cte, Expression, From, Identifier, Join, JoinKind, Merge, Null, Select, TableRef, Where,
    With,
};
use polyglot_sql::lineage::expand_cte_stars;
use polyglot_sql::optimizer::{QualifyColumnsOptions, QualifyTablesOptions, qualify_columns, qualify_tables};
use polyglot_sql::scope::{Scope, SourceKind, walk_in_scope};
use polyglot_sql::traversal::{ExpressionWalk, get_merge_target, transform_all};
use polyglot_sql::validation::{ValidationSchema, mapping_schema_from_validation_schema_with_dialect};
use polyglot_sql::{ColumnUseContext, LineageNode, TokenType, generate, parse_one};
use serde::Serialize;

use crate::answer::{Refusal, RefusalReason};
use crate::catalog::Catalog;
use crate::dialect::Dialect;
use crate::edge::{End, Hop, Kind, Paths};
use crate::relation::{Name, RelationName, names_cte, repeated, unrepeated};
use crate::workaround;

mod location;
mod naming;
mod reach;
mod words;

pub use location::{Clause, Location, SETS};
pub(crate) use naming::*;
pub use reach::Reach;
pub use words::{Place, Words, nesting, word};

/// The first word of a statement that makes it a write, though it does not parse, with the
/// words that it needs outside parentheses, before its first `AS` and anywhere, and whether it
/// replaces its target; the first row that fits says so, since after a `WITH` an `INSERT` holds
/// a `SELECT`, which may end in `FOR UPDATE`.
const WRITES: [(TokenType, &[TokenType], &[TokenType], bool); 14] = [
    (TokenType::Create, &[TokenType::View], &[], true),
    (TokenType::Create, &[TokenType::Table], &[TokenType::As], true),
    (TokenType::Alter, &[TokenType::View], &[TokenType::As], true),
    (TokenType::Insert, &[], &[], false),
    (TokenType::Update, &[], &[], false),
    (TokenType::Delete, &[], &[], false),
    (TokenType::Merge, &[], &[], false),
    (TokenType::With, &[], &[TokenType::Insert], false),
    (TokenType::With, &[], &[TokenType::Merge], false),
    (TokenType::With, &[], &[TokenType::Select], true),
    (TokenType::With, &[], &[TokenType::Update], false),
    (TokenType::With, &[], &[TokenType::Delete], false),
    (TokenType::With, &[], &[], true),
    (TokenType::Select, &[], &[TokenType::Into], true),
];

/// A write, from a request or a script: its id; its target, as the request or its statement
/// names it; whether it replaces its target; the relations that its pieces read, as they name
/// them, without repeats; its SQL, a query or a statement; the defaults in force there; and
/// its rank in the order in which the writes are given, a request's or the scripts'.
#[derive(Serialize)]
pub struct Write {
    pub id: String,
    pub target: RelationName,
    #[serde(skip)]
    pub replaces: bool,
    pub reads: Vec<RelationName>,
    #[serde(skip)]
    pub sql: String,
    #[serde(skip)]
    pub defaults: Vec<Name>,
    #[serde(skip)]
    pub rank: usize,
}

/// The names of a write's output columns, or, when a `*` leaves them unknown, the
/// relation that it reads, if any.
pub enum Outputs {
    Named(Vec<Name>),
    Unknown(Option<String>),
}

/// Where a subquery sits in the `SELECT` that holds it: in a clause, whose uses have the
/// context it gives; in the select list of the outermost query or of one of its
/// branches, at an output column's place; or in that of a CTE or a derived table, whose
/// name it gives with the column's.
#[derive(Clone)]
pub enum Holder {
    Clause(ColumnUseContext),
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
    pub owner: Option<Name>,
    pub placed: bool,
    pub column: Name,
    pub read: Name,
    pub computed: bool,
    pub join: JoinKind,
    pub right: Option<RelationName>,
}

/// One `SELECT` that a write is read into, as text; the target's columns onto which its
/// output columns map by position, or none where its query names them; whether it reads
/// the target's own row, whose conditions then give no edge; and its tree in the
/// statement, before generation, none where its text is the statement's; and its index among
/// the pieces that [`Write::read`] reads its statement into.
pub struct Piece {
    pub text: String,
    pub columns: Option<Vec<Name>>,
    pub own: bool,
    pub tree: Option<Expression>,
    pub index: usize,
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
/// name, but a derived table of `VALUES` with an alias, placed at its `VALUES`; the path of its
/// scope, as [`scopes`] writes it; and the names of its columns, as [`named`] gives them, none
/// where a `*` leaves them unknown. A step that several pieces hold is equal in each.
#[derive(Clone, PartialEq, Serialize)]
pub struct Step {
    pub kind: &'static str,
    pub name: Option<Name>,
    pub place: Option<Place>,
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

    /// The steps of the query whose scopes are `all`, as [`scopes`] gives them from `sql`, in the
    /// order of their places: each scope but the root, a table function's and a branch that is
    /// itself a set operation, a CTE placed at its name, a derived table of `VALUES` with an alias
    /// as [`workaround::unplaced_values`] places it, any other step at the `SELECT` that opens it,
    /// as [`workaround::unplaced_selects`] finds it, the nearest before the first column, alias or
    /// relation name that its own scope, or its first branch's, writes, not inside parentheses that
    /// close before that name; each with its columns, as [`named`] gives them under the CTEs that
    /// its scope sees.
    pub fn of_scopes(all: &[(String, &Scope, Option<Name>)], sql: &Sql) -> Vec<Step> {
        let kinds = [("ctes", "cte"), ("derived", "derived_table"), ("subqueries", "subquery"), ("branches", "branch")];
        let words = LazyCell::new(|| Words::read(&String::from_iter(&sql.chars), sql.dialect));
        let starts = Place::starts(&sql.chars);
        let step = |(path, scope, owner): &(String, &Scope, Option<Name>)| {
            // A branch that is itself a set operation, as `a union b union c` holds `a union b`,
            // is no step: its own branches are.
            let (_, kind) = (kinds.into_iter())
                .find(|(scoped, _)| Some(*scoped) == scope_steps(path).last().map(|step| step.1))
                .filter(|(_, kind)| *kind != "branch" || scope.union_scopes.is_empty())?;
            let first = std::iter::successors(Some(*scope), |scope| scope.union_scopes.first()).last()?;
            let written = match query_of(first) {
                Expression::Subquery(subquery) => &subquery.this,
                query => query,
            };
            let at = if kind == "cte" {
                first_name(&scope.expression)
            } else {
                workaround::unplaced_values(all, path, &words.tokens)
                    .or(first_name(written).and_then(|at| workaround::unplaced_selects(&words.tokens, at)))
            };
            let name = owner.clone().filter(|_| ["cte", "derived_table"].contains(&kind));
            let columns = named(query_of(scope), &ctes_in_scope(scope).collect::<Vec<_>>(), sql);
            let (place, columns) = (at.map(|at| Place::at(&starts, at)), columns.unwrap_or_default());
            Some(Step { kind, name, place, scope: path.clone(), columns })
        };
        Step::merged(all.iter().filter_map(step).collect())
    }

    /// `steps`, those of one or more pieces of a write, in the order of their places, those
    /// without one last; each step that several pieces hold, as a `MERGE`'s source, once.
    pub fn merged(mut steps: Vec<Step>) -> Vec<Step> {
        steps.sort_by_cached_key(|step| (step.place.is_none(), step.place, step.scope.clone()));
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

/// A piece's or a statement's SQL as characters, with the catalog, the dialect and the
/// defaults that it is read against.
pub struct Sql<'a> {
    pub chars: Vec<char>,
    pub catalog: &'a Catalog,
    pub dialect: Dialect,
    pub(crate) defaults: &'a [Name],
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

impl Reading<'_> {
    /// The target as the statement, whose characters are `sql`, names it, completed by
    /// `defaults`, or, for a query, `given`, a request's; refused when there is neither, or when
    /// the statement names another relation than `given`.
    pub fn target(
        &self,
        given: Option<&RelationName>,
        sql: &[char],
        dialect: Dialect,
        defaults: &[Name],
    ) -> Result<RelationName, Refusal> {
        let found = match self.table {
            None => given.cloned(),
            Some(table) => {
                RelationName::of(table, sql, dialect, defaults).filter(|found| given.is_none_or(|given| given == found))
            }
        };
        let other = || given.map_or("a relation that reads".to_string(), ToString::to_string);
        let detail = || format!("the statement does not write {}", other());
        found.ok_or_else(|| Refusal { reason: RefusalReason::OtherTarget, detail: detail() })
    }
}

impl Write {
    /// The write `id` that `tree`, a statement parsed from `sql`, is, under `defaults`, with the
    /// relations that each of its pieces reads; its rank left to whoever gives it. Its target is
    /// the one that the statement names, which must be `given` where a request gives one, or, for a
    /// query, `given`. Refused when the statement is not a write that the tool reads, or names
    /// another target.
    pub fn of(
        id: String,
        (tree, sql): (&Expression, &str),
        given: Option<&RelationName>,
        dialect: Dialect,
        defaults: Vec<Name>,
    ) -> Result<Write, Refusal> {
        let read = Write::read(tree, sql, dialect, 0)?;
        let found = read.target(given, &sql.chars().collect::<Vec<_>>(), dialect, &defaults)?;
        let target = given.cloned().unwrap_or(found);
        // Each piece's text, as answers read it: polyglot's scopes take no table from the
        // `Alias` that a `MERGE`'s tree holds for its target and its source.
        let related = read.pieces.iter().filter_map(|(tree, _)| {
            let piece = Write::text(tree.as_ref(), sql, dialect).ok()?;
            let (query, catalog) = (Write::query(&piece, dialect).ok()?, Catalog::default());
            let (sql, root) = (Sql::of(&piece, &catalog, dialect, &defaults), dialect.scope(&query));
            Some(Write::relations(&scopes(&root, &sql.chars, dialect), &sql, &query))
        });
        let related: Vec<RelationName> = related.flatten().collect();
        let reads = unrepeated(&related).cloned().collect();
        Ok(Write { id, target, replaces: read.replaces, reads, sql: sql.to_string(), defaults, rank: 0 })
    }

    /// The tree of `sql`, a request's statement, and its text as the engine reads it, without
    /// its comments, a view's first branch without its parentheses, and what bears on no
    /// lineage; refused when it does not parse.
    pub fn parsed(sql: &str, dialect: Dialect) -> Result<(Expression, String), Refusal> {
        let (words, mut chars) = (Words::read(sql, dialect), sql.chars().collect::<Vec<char>>());
        workaround::uncommented(&mut chars, &words.tokens);
        workaround::unparenthesized(&mut chars, &words);
        workaround::without_grants_and_tags(&mut chars, &words, dialect);
        let read = String::from_iter(chars);
        let tree = tracing::trace_span!("parse_one").in_scope(|| parse_one(&read, dialect.polyglot()));
        match tree {
            Ok(tree) => Ok((tree, read)),
            Err(error) => Err(Refusal { reason: RefusalReason::Unparsed, detail: error.to_string() }),
        }
    }

    /// The pieces that the write's statement is read into, and its target as the statement
    /// names it, as [`Write::read`] reads them. A contribute statement's pieces map onto the
    /// target's columns, as `catalog` knows them, or, the target unknown, onto those that the
    /// statement names; a piece that would need the target's columns is left out. Refused as
    /// [`Write::of`] refuses it, or when it names a column that the target lacks.
    pub fn pieces(&self, catalog: &Catalog, dialect: Dialect) -> Result<(RelationName, Vec<Piece>), Refusal> {
        let (statement, text) = Write::parsed(&self.sql, dialect)?;
        let sql: Vec<char> = text.chars().collect();
        let known = catalog.get(&self.target).map(|(_, columns)| columns);
        let reading = Write::read(&statement, &text, dialect, known.map_or(0, <[Name]>::len))?;
        let found = reading.target(Some(&self.target), &sql, dialect, &self.defaults)?;
        let mut pieces = Vec::new();
        for (index, (tree, named)) in reading.pieces.into_iter().enumerate() {
            let columns = match named {
                Columns::Named(columns) => columns?,
                Columns::Listed(identifiers) => columns(&identifiers, known, &sql, dialect)?,
            };
            if !reading.replaces && columns.is_none() {
                continue;
            }
            let tree = workaround::strings_aliased(tree, &statement, dialect);
            let text = Write::text(tree.as_ref(), &text, dialect)?;
            pieces.push(Piece { text, columns, own: reading.own, tree, index });
        }
        Ok((found, pieces))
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
                let columns = workaround::view_columns(&view.columns, &view.name, sql, dialect);
                (Some(&view.name), true, false, vec![(Some(view.query.clone()), Columns::Named(columns))])
            }
            Expression::AlterView(view) => {
                let query = (view.actions.iter())
                    .find_map(|action| match action {
                        AlterViewAction::AsSelect(query) => Some(query),
                        _ => None,
                    })
                    .ok_or_else(not_a_write)?;
                let columns = workaround::view_columns(&view.columns, &view.name, sql, dialect);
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

    /// Whether a statement that does not parse, whose words are `words`, replaces its target, by
    /// its words outside parentheses, as [`WRITES`] gives them; none where they make it no write.
    pub fn mode_by_words(words: &Words) -> Option<bool> {
        let words = words.kinds_outside();
        let head = words.split(|word| *word == TokenType::As).next()?;
        let needs = |needed: &[TokenType], among: &[TokenType]| needed.iter().all(|word| among.contains(word));
        let write = WRITES.iter().find(|(first, before, anywhere, _)| {
            words.first() == Some(first) && needs(before, head) && needs(anywhere, &words)
        });
        write.map(|(.., replaces)| *replaces)
    }

    /// The target of `text`, a statement that does not parse, whose words are `words`, where they
    /// make it a replace write: the name, completed by `defaults`, after its first `VIEW` or
    /// `TABLE` outside parentheses, past `IF NOT EXISTS`, or after a query's `INTO`; none where no
    /// name reads there.
    pub fn target_by_words(text: &str, words: &Words, dialect: Dialect, defaults: &[Name]) -> Option<RelationName> {
        (Write::mode_by_words(words) == Some(true)).then_some(())?;
        let opening: &[&str] = if ["SELECT", "WITH"].contains(&words.word(0)) { &["INTO"] } else { &["VIEW", "TABLE"] };
        let opened = words.outside(opening)?;
        let past = 3 * usize::from(words.follow(opened + 1, &["IF", "NOT", "EXISTS"]));
        let name = &words.tokens[opened + 1 + past..];
        // A part, then a dot and a part, as often as there are.
        let dots = name.iter().skip(1).step_by(2).take_while(|token| token.token_type == TokenType::Dot).count();
        let (first, last) = (name.first()?, name.get(2 * dots)?);
        let name: String = text.chars().skip(first.span.start).take(last.span.end - first.span.start).collect();
        RelationName::read(&name, dialect, defaults).ok()
    }

    /// The text of a piece of the statement `sql`, whose tree [`Write::read`] gives: the
    /// statement's own text for none, else the tree generated under the dialect; refused
    /// when it does not generate.
    pub fn text(tree: Option<&Expression>, sql: &str, dialect: Dialect) -> Result<String, Refusal> {
        let text = tree.map_or_else(|| Ok(sql.to_string()), |tree| generate(tree, dialect.polyglot()));
        text.map_err(|error| Refusal { reason: RefusalReason::Unparsed, detail: error.to_string() })
    }

    /// The query that `sql` holds, the outermost one when it is parenthesized, as the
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
    /// string literal in a `FROM` or a join, as [`workaround::identifier_literals`] reads them,
    /// ordered by their spelling.
    pub fn relations(all: &[(String, &Scope, Option<Name>)], sql: &Sql, query: &Expression) -> Vec<RelationName> {
        let mut relations: Vec<RelationName> =
            all.iter().flat_map(|(_, scope, _)| relations_of(scope, sql).map(|(_, relation)| relation)).collect();
        relations.extend(workaround::identifier_literals(query, sql));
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

    /// Of `listed`, the list of the columns of this write's target, those that a `*` of its query,
    /// `text`, takes from `relation`, the one relation that it reads: each that the query gives
    /// once if the relation has them all, since it gives twice a column that another of its items
    /// names. None where a `*` renames a column, which is then no namesake of the relation's.
    pub fn taken_by_star(
        &self,
        text: &str,
        relation: &RelationName,
        listed: &[Name],
        dialect: Dialect,
    ) -> Option<Vec<Name>> {
        let query = Write::query(text, dialect).ok()?;
        let all = Catalog::alone(relation, listed.to_vec())?;
        let names = named(&query, &[], &Sql::of(text, &all, dialect, &self.defaults)).ok()?;
        let once = |column: &&Name| names.iter().flatten().filter(|name| name == column).count() == 1;
        let renames = |node: &Expression| matches!(node, Expression::Star(star) if star.rename.is_some());
        (!query.dfs().any(renames)).then(|| listed.iter().filter(once).cloned().collect())
    }

    /// Each subquery of the query whose scopes `all` lists, parsed from `sql`, that no
    /// subquery holds, by the scope path that the engine gives it, with its holder; none
    /// for one that the engine numbers otherwise, or that follows a `*` in its select
    /// list, where its place would count the `*` as one. The engine numbers the subqueries
    /// of a `SELECT` by its `collect_subqueries`: the fields that hold them, in the order
    /// of its struct, each walked by `walk_in_scope`, finding a `Subquery` with no alias,
    /// the query of `EXISTS` and of `IN`, and that of `ANY` and `ALL` twice, as a
    /// quantifier's and as a `Subquery`; [`workaround::listed_holders`],
    /// [`workaround::clause_holders`], [`workaround::later_clause_holders`],
    /// [`workaround::subqueries_held`] and [`workaround::holders_at`] copy that numbering.
    pub fn holders(all: &[(String, &Scope, Option<Name>)], sql: &Sql) -> Vec<(String, Option<Holder>)> {
        let mut found = Vec::new();
        for (path, scope, owner) in all {
            let Expression::Select(select) = query_of(scope) else { continue };
            if scope_steps(path).any(|(_, kind, _)| ["subqueries", "udtfs"].contains(&kind)) {
                continue;
            }
            let filtering = workaround::in_filtering_branch(all, path);
            let listed = workaround::listed_holders(select, owner.as_ref(), filtering, sql);
            let clauses =
                listed.chain(workaround::clause_holders(select)).chain(workaround::later_clause_holders(select));
            let held: Vec<_> =
                clauses.flat_map(|(holder, clause)| workaround::subqueries_held(holder, clause)).collect();
            found.extend(workaround::holders_at(all, path, &held));
        }
        found
    }

    /// The keys that the joins of the query whose scopes `all` lists, parsed from `sql`,
    /// under `ctes`, those of its outermost `WITH`, merge in each of its `SELECT`s,
    /// selected bare, aliased or not, through a `*`, or read bare by an expression of its
    /// select list, as [`workaround::listed_reads`] and [`workaround::merged_keys`] find
    /// them; none when a join merges a key among sources whose columns are unknown, where
    /// its keys are not told.
    pub fn keys(all: &[(String, &Scope, Option<Name>)], ctes: &[&Cte], sql: &Sql) -> Option<Vec<Key>> {
        let mut keys = Vec::new();
        for (path, scope, owner) in all {
            let Expression::Select(select) = query_of(scope) else { continue };
            if !select.joins.iter().any(merges_keys) {
                continue;
            }
            let columns = joined(select, ctes, sql).ok()?;
            let listed = select.expressions.iter().flat_map(|item| workaround::listed_reads(item, &columns, sql));
            keys.extend(workaround::merged_keys(select, path, owner.as_ref(), &columns, listed.collect(), sql));
        }
        Some(keys)
    }
}

/// The kind with which a step's own `expression` gives its column: copy for a column,
/// aliased or not, derive for anything else.
pub fn expressed(mut expression: &Expression) -> Kind {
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
pub fn filters(set: &Scope, branch: usize) -> bool {
    branch == 1 && matches!(query_of(set), Expression::Intersect(_) | Expression::Except(_))
}

/// Whether the queries `one` and `other`, of the engine's scopes, are one: equal, an
/// equality that leaves out where names are written, and with the first name of each of
/// their nodes at one place, which tells apart two queries written alike: two CTEs by
/// their names, two set operations by their branches'.
fn same(one: &Expression, other: &Expression) -> bool {
    one == other && one.dfs().zip(other.dfs()).all(|(one, other)| first_name(one) == first_name(other))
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
