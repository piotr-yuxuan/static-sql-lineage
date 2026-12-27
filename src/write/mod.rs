// SPDX-License-Identifier: EUPL-1.2
//! A write as the request gives it: the pieces that its statement is read into, and the
//! query of each, the relations it reads, and the names of its output columns.

use std::borrow::Cow;
use std::cell::LazyCell;

use polyglot_sql::TokenType;
use polyglot_sql::expressions::Expression;
use polyglot_sql::traversal::ExpressionWalk;
use serde::Serialize;

use crate::engine::grammar::{Grammar, held};
use crate::engine::known::Known;
use crate::engine::naming::{ctes_in_scope, named, query_of, relations_of};
use crate::engine::scoped::{ScopeKind, ScopePath, Scoped, first_name};
use crate::engine::sql::Sql;
use crate::engine::words::{Words, covered};
use crate::engine::workaround;
use crate::shared::name::{Name, RelationName};
use crate::shared::text::{repeated, unrepeated};

mod graph;
mod location;
mod pivot;
mod place;
mod queries;
mod reading;
mod script;

pub use graph::Graph;
pub use location::{Clause, Location};
pub use place::Place;
pub use queries::Nesting;
pub use reading::Reading;
pub use script::{Finding, Position, Script, Scripted, Skipped};

/// The words that open a query, but a `(`.
const QUERIES: [&str; 2] = ["SELECT", "WITH"];

/// What makes a statement a write, though it does not parse: the words that it needs outside
/// parentheses, before its first `AS`, the first of them its own first word, and anywhere; and its
/// mode, none for a query that no write holds. The first row that fits says so, since after a
/// `WITH` an `INSERT` holds a `SELECT`, which may end in `FOR UPDATE`.
const WRITES: [(&[TokenType], &[TokenType], Option<Mode>); 15] = [
    (&[TokenType::Create, TokenType::View], &[], Some(Mode::Replace)),
    (&[TokenType::Create, TokenType::Table], &[TokenType::As], Some(Mode::Replace)),
    (&[TokenType::Alter, TokenType::View], &[TokenType::As], Some(Mode::Replace)),
    (&[TokenType::Insert], &[], Some(Mode::Contribute)),
    (&[TokenType::Update], &[], Some(Mode::Contribute)),
    (&[TokenType::Delete], &[], Some(Mode::Contribute)),
    (&[TokenType::Merge], &[], Some(Mode::Contribute)),
    (&[TokenType::With], &[TokenType::Insert], Some(Mode::Contribute)),
    (&[TokenType::With], &[TokenType::Merge], Some(Mode::Contribute)),
    (&[TokenType::With], &[TokenType::Select, TokenType::Into], Some(Mode::Replace)),
    (&[TokenType::With], &[TokenType::Select], None),
    (&[TokenType::With], &[TokenType::Update], Some(Mode::Contribute)),
    (&[TokenType::With], &[TokenType::Delete], Some(Mode::Contribute)),
    (&[TokenType::With], &[], Some(Mode::Replace)),
    (&[TokenType::Select], &[TokenType::Into], Some(Mode::Replace)),
];

/// Whether a write replaces its target, whose rows are then exactly its query's, or contributes to
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Replace,
    Contribute,
}

/// Why a statement is not read as a write, and nothing of it is known.
#[derive(Debug)]
pub struct Unread {
    pub reason: UnreadReason,
    pub detail: String,
}

impl Unread {
    /// What is not read for `reason`.
    pub fn of(reason: UnreadReason, detail: impl Into<String>) -> Unread {
        Unread { reason, detail: detail.into() }
    }

    /// What is not read where a query is needed: a statement of another kind.
    pub fn no_query() -> Unread {
        Unread::of(UnreadReason::NotAQuery, "a statement, not a query")
    }
}

/// The reasons for which a statement is not read.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnreadReason {
    Unparsed,
    NotAQuery,
    OtherTarget,
    Invalid,
    UnnamedColumn,
    DuplicateColumn,
}

/// A write, from a request or a script: its id; its target, as the request or its statement
/// names it; its mode; the relations that its pieces read, as they name
/// them, without repeats; its SQL, a query or a statement; the defaults in force there; and
/// its rank in the order in which the writes are given, a request's or the scripts'.
#[derive(Serialize)]
pub struct Write {
    pub id: String,
    pub target: RelationName,
    #[serde(skip)]
    pub mode: Mode,
    pub reads: Vec<RelationName>,
    #[serde(skip)]
    pub sql: String,
    #[serde(skip)]
    pub defaults: Vec<Name>,
    #[serde(skip)]
    pub rank: usize,
}

/// One `SELECT` that a write is read into, as text; the target's columns onto which its
/// output columns map by position, or none where its query names them; whether it reads
/// the target's own row, whose conditions then give no edge; its tree in the statement, before
/// generation; whether it is the whole statement, whose text is then its own; and its index among
/// the pieces that [`Write::read`] reads its statement into.
pub struct Piece {
    pub text: String,
    pub columns: Option<Vec<Name>>,
    pub own: bool,
    pub tree: Expression,
    pub whole: bool,
    pub index: usize,
}

impl Piece {
    /// The piece of `statement`, parsed from `sql`, whose tree is `tree`, none for the whole
    /// statement: the first one, whose query names its columns, and which is read as a part where the
    /// engine reads its tree from an `other` text than that of `sql`. Refused when its text does not
    /// generate, or when the whole statement is not a query.
    pub fn of(
        tree: Option<Expression>,
        (statement, other): (&Expression, &Option<String>),
        sql: &Sql,
    ) -> Result<Piece, Unread> {
        let whole = tree.is_none() && other.is_none();
        let (text, tree) = match tree {
            Some(tree) => (Write::text(&tree, sql.dialect)?, tree),
            None => {
                let text = other.as_deref().unwrap_or(sql.text).to_string();
                (text, held(statement.clone()).ok_or_else(Unread::no_query)?)
            }
        };
        Ok(Piece { text, columns: None, own: false, tree, whole, index: 0 })
    }

    /// The query that this piece's text holds: its tree, where it is the whole statement. Refused
    /// as [`Write::query`] refuses it.
    pub fn query(&self, dialect: &dyn Grammar) -> Result<Cow<'_, Expression>, Unread> {
        if self.whole { Ok(Cow::Borrowed(&self.tree)) } else { Write::query(&self.text, dialect).map(Cow::Owned) }
    }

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

    /// The text and the tree by which its statement, `statement`, gives this piece: the piece's own
    /// where it is the whole statement.
    pub fn written<'a>(&'a self, statement: &'a str) -> (&'a str, &'a Expression) {
        (if self.whole { &self.text } else { statement }, &self.tree)
    }

    /// The steps of this piece, whose query, parsed from `sql`, has the scopes `all`: read from its
    /// tree in `statement`, the text of its statement, whose scopes are the query's path for path,
    /// else from its own scopes, as [`Step::of_scopes`] gives them.
    pub fn steps(&self, all: &[Scoped], sql: &Sql, statement: &str) -> Vec<Step> {
        // A piece without a step has no scope but its root: its statement is not scoped.
        if self.whole || all.len() < 2 {
            return Step::of_scopes(all, sql);
        }
        let statement = Sql::of(statement, sql.dialect, sql.defaults, sql.catalog);
        Step::of_scopes(&Scoped::all(&sql.dialect.scope(&self.tree), Some(&statement)), &statement)
    }
}

/// A step of a write's query: a CTE, a derived table, a subquery or a branch of a set
/// operation, its kind as protocol 1 spells it; its name, a CTE's or a derived table's, as
/// the write spells it; its place in the write's SQL, none where its own scope writes no
/// name, but a derived table of `VALUES` with an alias, placed at its `VALUES`; the path of its
/// scope; and the names of its columns, as [`named`] gives them, none
/// where a `*` leaves them unknown. A step that several pieces hold is equal in each.
#[derive(Clone, PartialEq, Serialize)]
pub struct Step {
    pub kind: ScopeKind,
    pub name: Option<Name>,
    pub place: Option<Place>,
    #[serde(skip)]
    pub scope: ScopePath,
    #[serde(skip)]
    pub columns: Vec<Option<Name>>,
}

impl Step {
    /// The steps of the query whose scopes are `all`, parsed from `sql`, in the
    /// order of their places: each scope but the root, a table function's and a branch that is
    /// itself a set operation, a CTE placed at its name, a derived table of `VALUES` with an alias
    /// as [`workaround::unplaced_values`] places it, any other step at the `SELECT` that opens it,
    /// or at the `FROM` with which DuckDB's may begin, as [`workaround::unplaced_queries`] finds it
    /// before the first column, alias or relation name that its own scope, or its first branch's,
    /// writes; each with its columns, as [`named`] gives them under the CTEs that its scope sees.
    pub fn of_scopes(all: &[Scoped], sql: &Sql) -> Vec<Step> {
        let words = LazyCell::new(|| Words::read(sql.text, sql.dialect));
        let starts = Place::starts(&sql.chars);
        let step = |scoped: &Scoped| {
            let (kind, scope) = (scoped.step_kind()?, scoped.scope);
            let at = if kind == ScopeKind::Cte {
                first_name(&scope.expression)
            } else {
                workaround::unplaced_values(all, &scoped.path, &words.tokens)
                    .or(scoped.first_name().and_then(|at| workaround::unplaced_queries(&words, at)))
            };
            let name = scoped.owner.clone().filter(|_| [ScopeKind::Cte, ScopeKind::DerivedTable].contains(&kind));
            let columns = named(query_of(scope), &ctes_in_scope(scope).collect::<Vec<_>>(), sql);
            let (place, columns) = (at.map(|at| Place::at(&starts, at)), columns.unwrap_or_default());
            Some(Step { kind, name, place, scope: scoped.path.clone(), columns })
        };
        Step::merged(all.iter().filter_map(step).collect())
    }

    /// `steps`, those of one or more pieces of a write, in the order of their places, those
    /// without one last; each step that several pieces hold, as a `MERGE`'s source, once.
    pub fn merged(mut steps: Vec<Step>) -> Vec<Step> {
        steps.sort_by_cached_key(|step| (step.place.is_none(), step.place, step.scope.to_string()));
        steps.dedup();
        steps
    }
}

impl Write {
    /// The write `id` that `tree`, a statement parsed from `sql`, is, with the relations that each
    /// of its pieces reads; its rank left to whoever gives it. Its target is the one that the
    /// statement names, which must be `given` where a request gives one, or, for a query, `given`.
    /// Refused when the statement is not a write that the tool reads, or names another target.
    pub fn of(id: String, tree: &Expression, sql: &Sql, given: Option<&RelationName>) -> Result<Write, Unread> {
        let read = Write::read(tree, sql, 0)?;
        let found = read.target(given, sql)?;
        let target = given.cloned().unwrap_or(found);
        let related = |query: &Expression, sql: &Sql| {
            Write::relations(&Scoped::all(&sql.dialect.scope(query), Some(sql)), sql, query)
        };
        // Each piece in the text that answers read: polyglot's scopes take no table from the
        // `Alias` that a `MERGE`'s tree holds for its target and its source.
        let related = read.pieces.iter().filter_map(|(piece, _)| {
            let Some(piece) = piece else { return Some(related(&held(tree.clone())?, sql)) };
            let text = Write::text(piece, sql.dialect).ok()?;
            let query = Write::query(&text, sql.dialect).ok()?;
            Some(related(&query, &Sql::of(&text, sql.dialect, sql.defaults, None)))
        });
        let related: Vec<RelationName> = related.flatten().collect();
        let reads = unrepeated(&related).cloned().collect();
        let (text, defaults) = (sql.text.to_string(), sql.defaults.to_vec());
        Ok(Write { id, target, mode: read.mode, reads, sql: text, defaults, rank: 0 })
    }

    /// The tree of `sql`, a request's statement, and its text as the engine reads it, without
    /// its comments, the parentheses of a set operation's branches, and what bears on no
    /// lineage, with the other text, if any, from which the engine reads that tree, as
    /// [`workaround::parsed`] gives it; refused when it does not parse.
    pub fn parsed(sql: &str, dialect: &dyn Grammar) -> Result<(Expression, String, Option<String>), Unread> {
        let (words, chars) = workaround::given(sql, dialect);
        let read = String::from_iter(chars);
        let parsed = workaround::parsed(&read, &words, dialect);
        let (tree, other) = parsed.map_err(|error| Unread::of(UnreadReason::Unparsed, error.to_string()))?;
        Ok((tree, read, other))
    }

    /// The pieces that the write's statement is read into, and its target as the statement
    /// names it, as [`Write::read`] reads them. A contribute statement's pieces map onto the
    /// target's columns, as `catalog` knows them, or, the target unknown, onto those that the
    /// statement names; a piece that would need the target's columns is left out. Refused as
    /// [`Write::of`] refuses it, or when it names a column that the target lacks.
    pub fn pieces(&self, catalog: &dyn Known, dialect: &dyn Grammar) -> Result<(RelationName, Vec<Piece>), Unread> {
        let (statement, text, other) = Write::parsed(&self.sql, dialect)?;
        let sql = Sql::of(&text, dialect, &self.defaults, Some(catalog));
        let known = sql.columns(&self.target).map(|(_, columns)| columns);
        let reading = Write::read(&statement, &sql, known.map_or(0, <[Name]>::len))?;
        let found = reading.target(Some(&self.target), &sql)?;
        let mut pieces = Vec::new();
        for (index, (tree, named)) in reading.pieces.into_iter().enumerate() {
            let columns = named.of_target(known, &sql)?;
            if reading.mode == Mode::Contribute && columns.is_none() {
                continue;
            }
            let tree = workaround::strings_aliased(tree, &statement, dialect);
            pieces.push(Piece { index, columns, own: reading.own, ..Piece::of(tree, (&statement, &other), &sql)? });
        }
        Ok((found, pieces))
    }

    /// The target, the mode and the pieces of `statement`, parsed from `sql`, before their
    /// columns are mapped onto the target's, a target of `width` columns, as [`Reading`] reads
    /// each kind of statement. Refused when it is not a write that the tool reads.
    pub fn read<'a>(statement: &'a Expression, sql: &Sql, width: usize) -> Result<Reading<'a>, Unread> {
        let read = match statement {
            Expression::CreateView(view) => Some(Reading::of_view(&view.name, &view.columns, &view.query, sql)),
            Expression::AlterView(view) => {
                Reading::altered(&view.actions).map(|query| Reading::of_view(&view.name, &view.columns, query, sql))
            }
            Expression::CreateTable(create) => Reading::of_table(create, sql),
            Expression::Insert(insert) => Reading::of_insert(insert),
            Expression::Update(update) => Reading::of_update(update, sql),
            Expression::Delete(delete) => Some(Reading::of_delete(delete, width)),
            Expression::Merge(merge) => Reading::of_merge(statement, merge, width),
            query => Reading::of_query(query),
        };
        let detail = "not a write that the tool reads".to_string();
        read.ok_or(Unread::of(UnreadReason::NotAQuery, detail))
    }

    /// The mode of a statement that does not parse, whose words are `words`, by its words
    /// outside parentheses, as [`WRITES`] gives them; none where they make it no write.
    pub fn mode_by_words(words: &Words) -> Option<Mode> {
        let words = words.kinds_outside();
        let head = words.split(|word| *word == TokenType::As).next()?;
        let needs = |needed: &[TokenType], among: &[TokenType]| needed.iter().all(|word| among.contains(word));
        let row = WRITES.iter().find(|(before, anywhere, _)| {
            words.first() == before.first() && needs(before, head) && needs(anywhere, &words)
        });
        row.and_then(|(.., mode)| *mode)
    }

    /// The target of `sql`, a statement that does not parse, whose words are `words`, where they
    /// make it a replace write: the name after its first `VIEW` or
    /// `TABLE` outside parentheses, past `IF NOT EXISTS`, or after a query's `INTO`; none where no
    /// name reads there.
    pub fn target_by_words(sql: &Sql, words: &Words) -> Option<RelationName> {
        (Write::mode_by_words(words) == Some(Mode::Replace)).then_some(())?;
        let opening: &[&str] = if QUERIES.contains(&words.word(0)) { &["INTO"] } else { &["VIEW", "TABLE"] };
        let opened = words.outside(opening)?;
        let past = 3 * usize::from(words.follow(opened + 1, &["IF", "NOT", "EXISTS"]));
        let name = &words.tokens[opened + 1 + past..];
        // A part, then a dot and a part, as often as there are.
        let dots = name.iter().skip(1).step_by(2).take_while(|token| token.token_type == TokenType::Dot).count();
        let name: String = sql.chars[covered(name.get(..=2 * dots)?)].iter().collect();
        sql.dialect.relation_spelled(&name, sql.defaults).ok()
    }

    /// The text of a piece of a statement whose tree is `tree`, generated under `dialect`; refused
    /// when it does not generate.
    pub fn text(tree: &Expression, dialect: &dyn Grammar) -> Result<String, Unread> {
        dialect.generated(tree).map_err(|error| Unread::of(UnreadReason::Unparsed, error.to_string()))
    }

    /// The query that `sql` holds, as [`Grammar::query`] reads it; refused when it is not one
    /// statement, or not a query.
    pub fn query(sql: &str, dialect: &dyn Grammar) -> Result<Expression, Unread> {
        let query = dialect.query(sql).map_err(|error| Unread::of(UnreadReason::Unparsed, error.to_string()))?;
        query.ok_or_else(Unread::no_query)
    }

    /// The relations that `query`, parsed from `sql`, whose scopes `all` lists, reads: its
    /// table references that name no CTE in scope, as the engine scopes them and as the
    /// dialect compares names, and those that Snowflake's `IDENTIFIER` names by its one
    /// string literal in a `FROM` or a join, as [`workaround::identifier_literals`] reads them,
    /// ordered by their spelling.
    pub fn relations(all: &[Scoped], sql: &Sql, query: &Expression) -> Vec<RelationName> {
        let mut relations: Vec<RelationName> =
            all.iter().flat_map(|scoped| relations_of(scoped.scope, sql).map(|(_, relation)| relation)).collect();
        relations.extend(workaround::identifier_literals(query, sql));
        relations.sort_by_key(ToString::to_string);
        relations
    }

    /// The names of the output columns of `query`, parsed from `sql`, as [`named`] gives
    /// them, or `columns` onto which they map by position, or, where a `*` leaves them unknown, the
    /// relation that it reads, if any; refused when they are not as many as `columns`, or when one
    /// is unnamed, or two are named alike.
    pub fn outputs(
        sql: &Sql,
        query: &Expression,
        columns: Option<&[Name]>,
    ) -> Result<Result<Vec<Name>, Option<String>>, Unread> {
        Write::mapped(named(query, &[], sql), columns)
    }

    /// The names of the output columns of a query that gives them `names`, as [`Write::outputs`] says.
    pub fn mapped(
        names: Result<Vec<Option<Name>>, Option<String>>,
        columns: Option<&[Name]>,
    ) -> Result<Result<Vec<Name>, Option<String>>, Unread> {
        let names = match names {
            Ok(names) => names,
            Err(relation) => return Ok(Err(relation)),
        };
        let names = match columns {
            Some(columns) if columns.len() == names.len() => columns.iter().cloned().map(Some).collect(),
            Some(columns) => {
                let detail = format!("{} output columns for {} columns", names.len(), columns.len());
                return Err(Unread::of(UnreadReason::Invalid, detail));
            }
            None => names,
        };
        if let Some(index) = names.iter().position(Option::is_none) {
            let detail = format!("output column {} has no name", index + 1);
            return Err(Unread::of(UnreadReason::UnnamedColumn, detail));
        }
        let names: Vec<Name> = names.into_iter().flatten().collect();
        if let Some(name) = repeated(&names) {
            let detail = format!("two output columns are named {name}");
            return Err(Unread::of(UnreadReason::DuplicateColumn, detail));
        }
        Ok(Ok(names))
    }

    /// Of `listed`, the list of the columns of this write's target, those that a `*` of its query,
    /// `text`, takes from the one relation that it reads: each that the query gives once where that
    /// relation has them all, as `all` says, since it gives twice a column that another of its
    /// items names. None where a `*` renames a column, which is then no namesake of the relation's.
    pub fn taken_by_star(
        &self,
        text: &str,
        all: &dyn Known,
        listed: &[Name],
        dialect: &dyn Grammar,
    ) -> Option<Vec<Name>> {
        let query = Write::query(text, dialect).ok()?;
        let names = named(&query, &[], &Sql::of(text, dialect, &self.defaults, Some(all))).ok()?;
        let once = |column: &&Name| names.iter().flatten().filter(|name| name == column).count() == 1;
        let renames = |node: &Expression| matches!(node, Expression::Star(star) if star.rename.is_some());
        (!query.dfs().any(renames)).then(|| listed.iter().filter(once).cloned().collect())
    }
}
