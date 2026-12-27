// SPDX-License-Identifier: EUPL-1.2
//! A write as the request gives it: the pieces that its statement is read into, and the
//! query of each, the relations it reads, and the names of its output columns.

use polyglot_sql::TokenType;
use polyglot_sql::expressions::Expression;
use polyglot_sql::traversal::ExpressionWalk;
use serde::Serialize;

use crate::engine::grammar::Grammar;
use crate::engine::known::Known;
use crate::engine::query::Queried;
use crate::engine::sql::Sql;
use crate::engine::steps::{Ancestry, StepKind};
use crate::engine::words::{QUERIES, Words, covered};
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
pub use location::Location;
pub use place::Place;
pub use queries::Nesting;
use reading::Columns;
pub use reading::Reading;
pub use script::{Finding, Position, Script, Scripted, Skipped};

/// What makes a statement a write, though it does not parse: the words that it needs outside
/// parentheses, those of [`Words::head`], the first of them its own first word, and anywhere; and its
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

/// Why a statement is not read as a write, or why the write that it is is refused.
#[derive(Debug)]
pub struct Unread {
    pub reason: UnreadReason,
    pub detail: String,
}

impl Unread {
    /// What is not read, or refused, for `reason`.
    pub fn of(reason: UnreadReason, detail: impl Into<String>) -> Unread {
        Unread { reason, detail: detail.into() }
    }
}

/// The reasons for which a statement is not read, then those for which a write is refused.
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
    pub may_read_any: bool,
    #[serde(skip)]
    pub sql: String,
    #[serde(skip)]
    pub defaults: Vec<Name>,
    #[serde(skip)]
    pub rank: usize,
}

/// One query that a write is read into: its tree in the statement; the target's columns onto which its output columns
/// map by position, or none where it names them, or where nobody knows those of a contribute write's target; whether a
/// contribute statement lists these columns of the target, rather than takes them all; whether it reads the target's
/// own row, whose conditions then give no edge; and its index among the pieces that [`Write::read`] reads its statement
/// into.
pub struct Piece {
    pub columns: Option<Vec<Name>>,
    pub listed: bool,
    pub own: bool,
    pub tree: Expression,
    pub index: usize,
}

impl Piece {
    /// The target's columns, `known`, onto which `pieces`, a contribute write's, map, in its
    /// order; or, without `known`, those that the statement names, or that an `INSERT` fills by their places.
    pub fn target_columns(pieces: &[Piece], known: Option<&[Name]>) -> Vec<Name> {
        let mapped = pieces.iter().filter(|piece| piece.listed || !piece.own || known.is_some());
        let mapped = mapped.flat_map(|piece| piece.columns.iter().flatten());
        match known {
            Some(known) => {
                known.iter().filter(|column| mapped.clone().any(|other| other == *column)).cloned().collect()
            }
            None => mapped.cloned().collect(),
        }
    }

    /// Whether the statement names each column that it mentions of its target, one that nobody describes: it lists those
    /// that it fills, and reads nothing beside the target's row, where a name alone may be a column of it.
    pub fn names_all(pieces: &[Piece]) -> bool {
        pieces.iter().all(|piece| piece.listed && !piece.own)
    }
}

/// A step of a write's query: a CTE, a derived table, a subquery or a branch of a set operation, its kind as protocol 1
/// spells it; its name, a CTE's or a derived table's, as the write spells it; its place in the write's SQL, none where
/// its own scope writes no name, but a derived table of `VALUES` with an alias, placed at its `VALUES`; its ancestry;
/// and the names of its columns, none where a `*` leaves them unknown. A step that several pieces hold is equal in
/// each.
#[derive(Clone, PartialEq, Serialize)]
pub struct Step {
    pub kind: StepKind,
    pub name: Option<Name>,
    pub place: Option<Place>,
    #[serde(skip)]
    pub ancestry: Ancestry,
    #[serde(skip)]
    pub columns: Vec<Option<Name>>,
}

impl Step {
    /// `steps`, those of one or more pieces of a write, in the order of their places, those
    /// without one last; each step that several pieces hold, as a `MERGE`'s source, once.
    pub fn merged(mut steps: Vec<Step>) -> Vec<Step> {
        steps.sort_by_cached_key(|step| (step.place.is_none(), step.place, step.ancestry.clone()));
        let mut merged: Vec<Step> = Vec::new();
        for step in steps {
            if !merged.iter().rev().take_while(|known| known.place == step.place).any(|known| known.is(&step)) {
                merged.push(step);
            }
        }
        merged
    }

    /// Whether `other`, of the same write, is this step: at the same place, wherever each piece holds it; or,
    /// without a place, of the same ancestry.
    pub fn is(&self, other: &Step) -> bool {
        let alike = self.place.is_some() || self.ancestry == other.ancestry;
        alike && (self.kind, &self.name, self.place) == (other.kind, &other.name, other.place)
    }
}

impl Write {
    /// The write `id` that `tree`, a statement parsed from `sql`, is, with the relations that each
    /// of its pieces reads; its rank left to whoever gives it. Its target is the one that the
    /// statement names, which must be `given` where a request gives one, or, for a query, `given`.
    /// Refused when the statement is not a write that the tool reads, or names another target.
    pub fn of(id: String, tree: &Expression, sql: &Sql, given: Option<&RelationName>) -> Result<Write, Unread> {
        let read = Write::read(tree, sql, 0)?;
        let count = read.pieces.len();
        let read = read.returning(tree, sql);
        let found = read.target(given, sql)?;
        let target = given.cloned().unwrap_or(found);
        let mut may_read_any = false;
        let related = read.pieces.iter().enumerate().map(|(at, (query, ..))| {
            let queries = Nesting::queries(query, sql);
            may_read_any |= queries.may_read_any;
            // What a statement gives back is of the rows that it writes: it does not read its target for that.
            let read = queries.relations().filter(|relation| at < count || **relation != target);
            let mut relations: Vec<RelationName> = read.cloned().collect();
            relations.sort_by_key(ToString::to_string);
            relations
        });
        let related: Vec<RelationName> = related.flatten().collect();
        let reads = unrepeated(&related).cloned().collect();
        let (text, defaults) = (sql.text.to_string(), sql.defaults.to_vec());
        Ok(Write { id, target, mode: read.mode, reads, may_read_any, sql: text, defaults, rank: 0 })
    }

    /// Whether it reads `relation`, or something that nobody can name.
    pub fn may_read(&self, relation: &RelationName) -> bool {
        self.may_read_any || self.reads.contains(relation)
    }

    /// The tree of `sql`, a request's statement, whose places are those of `sql`; refused when it does not
    /// parse.
    pub fn parsed(sql: &str, dialect: &dyn Grammar) -> Result<Expression, Unread> {
        workaround::parsed(sql, dialect).map_err(|error| Unread::of(UnreadReason::Unparsed, error.to_string()))
    }

    /// The pieces that the write's statement is read into, and its target as the statement
    /// names it, as [`Write::read`] reads them. A contribute statement's pieces map onto the
    /// target's columns, as `catalog` knows them, or, the target unknown, onto those that the
    /// statement names, if any. Refused as [`Write::of`] refuses it, or when it names a column that the
    /// target lacks.
    pub fn pieces(&self, catalog: &dyn Known, dialect: &dyn Grammar) -> Result<(RelationName, Vec<Piece>), Unread> {
        let statement = Write::parsed(&self.sql, dialect)?;
        let sql = Sql::of(&self.sql, dialect, &self.defaults, Some(catalog));
        let known = sql.columns(&self.target).map(|(_, columns)| columns);
        let reading = Write::read(&statement, &sql, known.map_or(0, <[Name]>::len))?.returning(&statement, &sql);
        let found = reading.target(Some(&self.target), &sql)?;
        let mut pieces = Vec::new();
        for (index, (tree, named, own)) in reading.pieces.into_iter().enumerate() {
            let listed = matches!(&named, Columns::Listed(columns) if !columns.is_empty());
            let columns = named.of_target(known, &sql)?;
            pieces.push(Piece { index, columns, listed, own, tree });
        }
        Ok((found, pieces))
    }

    /// The target, the mode and the pieces of `statement`, parsed from `sql`, before their
    /// columns are mapped onto the target's, a target of `width` columns, as [`Reading`] reads
    /// each kind of statement, but for what it gives back. Refused when it is not a write that the tool reads.
    pub fn read<'a>(statement: &'a Expression, sql: &Sql, width: usize) -> Result<Reading<'a>, Unread> {
        let read = match statement {
            Expression::CreateView(view) => Some(Reading::of_view(&view.name, &view.columns, &view.query, sql)),
            Expression::AlterView(view) => {
                Reading::altered(&view.actions).map(|query| Reading::of_view(&view.name, &view.columns, query, sql))
            }
            Expression::CreateTable(create) => Reading::of_table(create, sql),
            Expression::Insert(insert) => Reading::of_insert(insert, sql, width),
            Expression::Update(update) => Reading::of_update(update, sql),
            Expression::Delete(delete) => Some(Reading::of_delete(delete, sql, width)),
            Expression::Merge(merge) => Reading::of_merge(statement, merge, width),
            query => Reading::of_query(query),
        };
        let detail = "not a write that the tool reads".to_string();
        read.ok_or(Unread::of(UnreadReason::NotAQuery, detail))
    }

    /// The mode of a statement that does not parse, whose words are `words`, by its words
    /// outside parentheses, as [`WRITES`] gives them; none where they make it no write.
    pub fn mode_by_words(words: &Words) -> Option<Mode> {
        let (head, words) = (words.head(), words.kinds_outside());
        let needs = |needed: &[TokenType], among: &[TokenType]| needed.iter().all(|word| among.contains(word));
        let row = WRITES.iter().find(|(before, anywhere, _)| {
            words.first() == before.first() && needs(before, &head) && needs(anywhere, &words)
        });
        row.and_then(|(.., mode)| *mode)
    }

    /// The target of `sql`, a statement that does not parse, whose words are `words`, where they
    /// make it a replace write: the name after its first `VIEW` or
    /// `TABLE` outside parentheses, past `IF NOT EXISTS`, or after a query's `INTO`; none where no
    /// name reads there, or where a call says it, as that of `IDENTIFIER` on a text does.
    pub fn target_by_words(sql: &Sql, words: &Words) -> Option<RelationName> {
        (Write::mode_by_words(words) == Some(Mode::Replace)).then_some(())?;
        let opening: &[&str] = if QUERIES.contains(&words.word(0)) { &["INTO"] } else { &["VIEW", "TABLE"] };
        let opened = words.outside(opening)?;
        let past = 3 * usize::from(words.follow(opened + 1, &["IF", "NOT", "EXISTS"]));
        let start = opened + 1 + past;
        let name = words
            .tokens
            .get(start..)
            .filter(|_| words.word(start) != "AS" && !words.follow(start, &["IDENTIFIER", "("]))?;
        // A part, then a dot and a part, as often as there are.
        let dots = name.iter().skip(1).step_by(2).take_while(|token| token.token_type == TokenType::Dot).count();
        let name: String = sql.chars[covered(name.get(..=2 * dots)?)].iter().collect();
        sql.dialect.relation_spelled(&name, sql.defaults).ok()
    }

    /// Whether `sql`, a statement that is refused, whose words are `words`, replaces `target`, for which a
    /// request gives it: a query, or a replace write whose name, where it reads, is that of `target`.
    pub fn replaces_by_words(sql: &Sql, words: &Words, target: &RelationName) -> bool {
        match Write::mode_by_words(words) {
            Some(Mode::Replace) => Write::target_by_words(sql, words).is_none_or(|named| named == *target),
            Some(Mode::Contribute) => false,
            None => words.word(0) == "(" || QUERIES.contains(&words.word(0)),
        }
    }

    /// The names of the output columns of `query`, that of `piece`, one of this write's, or its columns, onto which
    /// they map by position; none where nobody knows the target's; or, where a `*` leaves them unknown, the
    /// relation that it reads, if any. Refused when they are not as many as the columns of `piece`, or when one is
    /// unnamed, or two are named alike.
    pub fn mapped(&self, query: &Queried, piece: &Piece) -> Result<Result<Vec<Name>, Option<String>>, Unread> {
        let columns = piece.columns.as_deref();
        let count = columns.map(<[Name]>::len);
        let names = if count.is_some() { query.names_in_place(count) } else { query.names() };
        let names = match names.told() {
            Ok(names) => names,
            Err(relation) => return Ok(Err(relation)),
        };
        let names = match columns {
            None if self.takes_by_position(piece) => Vec::new(),
            Some(columns) if columns.len() == names.len() => columns.iter().cloned().map(Some).collect(),
            Some(columns) => {
                let detail = format!("{} output columns for {} columns", names.len(), columns.len());
                return Err(Unread::of(UnreadReason::Invalid, detail));
            }
            None => names,
        };
        Write::each_named(names).map(Ok)
    }

    /// Whether the target takes the output columns of `piece`, one of this write's, by their positions, not by their
    /// names.
    pub fn takes_by_position(&self, piece: &Piece) -> bool {
        self.mode == Mode::Contribute || piece.columns.is_some()
    }

    /// `names`, those of the output columns of a query; refused where one is unnamed, or two are named alike.
    pub fn each_named(names: Vec<Option<Name>>) -> Result<Vec<Name>, Unread> {
        if let Some(index) = names.iter().position(Option::is_none) {
            let detail = format!("output column {} has no name", index + 1);
            return Err(Unread::of(UnreadReason::UnnamedColumn, detail));
        }
        let names: Vec<Name> = names.into_iter().flatten().collect();
        if let Some(name) = repeated(&names) {
            let detail = format!("two output columns are named {name}");
            return Err(Unread::of(UnreadReason::DuplicateColumn, detail));
        }
        Ok(names)
    }

    /// Of `listed`, the list of the columns of this write's target, those that a `*` of its query, `piece`,
    /// takes from the one relation that it reads: each that the query gives once where that relation has them
    /// all, as `all` says, since it gives twice a column that another of its items names. None where a `*`
    /// renames a column, which is then no namesake of the relation's.
    pub fn taken_by_star(
        &self,
        piece: &Piece,
        all: &dyn Known,
        listed: &[Name],
        dialect: &dyn Grammar,
    ) -> Option<Vec<Name>> {
        let sql = Sql::of(&self.sql, dialect, &self.defaults, Some(all));
        let names = Nesting::queries(&piece.tree, &sql).all[0].names().told().ok()?;
        let once = |column: &&Name| names.iter().flatten().filter(|name| name == column).count() == 1;
        let renames = |node: &Expression| matches!(node, Expression::Star(star) if star.rename.is_some());
        (!piece.tree.dfs().any(renames)).then(|| listed.iter().filter(once).cloned().collect())
    }
}
