// SPDX-License-Identifier: EUPL-1.2
//! A write's statement read into pieces, each a `SELECT`, by its kind.

use polyglot_sql::expressions::{
    AlterViewAction, CreateTable, Delete, Expression, From, Identifier, Insert, Join, Merge, Null, Select, TableRef,
    Update, ViewColumn, Where, With,
};
use polyglot_sql::traversal::{ExpressionWalk, get_merge_target};

use super::{Mode, known_by};
use crate::answer::{Refusal, RefusalReason};
use crate::dialect::Dialect;
use crate::engine::workaround;
use crate::relation::{Name, RelationName};
use crate::shared::text::repeated;

/// The columns of a piece as its statement names them: a replace write's column list,
/// none where its query names them, or why the list is refused; or the identifiers of a
/// contribute write's list, which name columns of the target, every column for none.
pub enum Columns {
    Named(Result<Option<Vec<Name>>, Refusal>),
    Listed(Vec<Identifier>),
}

impl Columns {
    /// The columns themselves: as a replace write names them; for a contribute write's list,
    /// parsed from `sql`, the target's columns that it names, as `known`, the target's columns,
    /// spells them, or as `sql` does when the target is unknown or lacks one; or, for no
    /// identifier, every column of the target, unknown with it. Refused when one does not read as a
    /// name, or is named twice.
    pub fn of_target(
        self,
        known: Option<&[Name]>,
        sql: &[char],
        dialect: Dialect,
    ) -> Result<Option<Vec<Name>>, Refusal> {
        let identifiers = match self {
            Columns::Named(columns) => return columns,
            Columns::Listed(identifiers) => identifiers,
        };
        let unread = || Refusal::of(RefusalReason::Invalid, "a column of its list does not read as a name");
        let named: Option<Vec<Name>> = identifiers.iter().map(|named| Name::of(named, sql, dialect)).collect();
        let named = named.ok_or_else(unread)?;
        if let Some(name) = repeated(&named) {
            return Err(Refusal::of(RefusalReason::Invalid, format!("the statement names {name} twice")));
        }
        if named.is_empty() {
            return Ok(known.map(<[Name]>::to_vec));
        }
        let spelled = |name| known.into_iter().flatten().find(|column| **column == name).cloned().unwrap_or(name);
        Ok(Some(named.into_iter().map(spelled).collect()))
    }
}

/// A write's statement read without the catalog: the table that it names as its target,
/// none for a query's; its mode; whether its pieces read its own
/// row; and each piece, its tree or none for the statement's own text, with its columns.
pub struct Reading<'a> {
    pub table: Option<&'a TableRef>,
    pub mode: Mode,
    pub own: bool,
    pub pieces: Vec<(Option<Expression>, Columns)>,
}

impl<'a> Reading<'a> {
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
        found.ok_or_else(|| Refusal::of(RefusalReason::OtherTarget, detail()))
    }
    /// The query that `actions`, those of an `ALTER VIEW`, give the view; none where none does.
    pub fn altered(actions: &[AlterViewAction]) -> Option<&Expression> {
        actions.iter().find_map(|action| match action {
            AlterViewAction::AsSelect(query) => Some(&**query),
            _ => None,
        })
    }

    /// The reading of a `CREATE VIEW` or an `ALTER VIEW` of the table `name`, parsed from `sql`: one
    /// piece, its `query`, onto its list, `columns`, if any.
    pub fn of_view(
        name: &'a TableRef,
        columns: &[ViewColumn],
        query: &Expression,
        sql: &str,
        dialect: Dialect,
    ) -> Reading<'a> {
        let columns = Columns::Named(workaround::view_columns(columns, name, sql, dialect));
        Reading { table: Some(name), mode: Mode::Replace, own: false, pieces: vec![(Some(query.clone()), columns)] }
    }

    /// The reading of `create`, a `CREATE TABLE ... AS` parsed from `sql`: one piece, its query, onto
    /// its column list, if any; none for a `CREATE TABLE` without a query.
    pub fn of_table(create: &'a CreateTable, sql: &str, dialect: Dialect) -> Option<Reading<'a>> {
        let chars: Vec<char> = sql.chars().collect();
        let query = with(create.as_select.clone()?, create.with_cte.clone());
        let columns = create.columns.iter().map(|column| Name::of(&column.name, &chars, dialect));
        let columns = columns.collect::<Option<Vec<Name>>>().filter(|columns| !columns.is_empty());
        let pieces = vec![(Some(query), Columns::Named(Ok(columns)))];
        Some(Reading { table: Some(&create.name), mode: Mode::Replace, own: false, pieces })
    }

    /// The reading of `insert`: one piece, its query, onto its column list; none for an `INSERT`
    /// without a query or `BY NAME`.
    pub fn of_insert(insert: &'a Insert) -> Option<Reading<'a>> {
        let query = with(insert.query.clone().filter(|_| !insert.by_name)?, insert.with.clone());
        let pieces = vec![(Some(query), Columns::Listed(insert.columns.clone()))];
        Some(Reading { table: Some(&insert.table), mode: Mode::Contribute, own: false, pieces })
    }

    /// The reading of `update`, parsed from `sql`: one piece, the `SELECT` of its values over its
    /// sources, its target among them, onto the columns that it sets; none where one of these is
    /// not a column.
    pub fn of_update(update: &'a Update, sql: &str, dialect: Dialect) -> Option<Reading<'a>> {
        // T-SQL's `UPDATE a ... FROM t AS a` names as its target the source that `a`
        // names; any other target is added to the sources.
        let chars: Vec<char> = sql.chars().collect();
        let known_as = |table: &TableRef| Name::of(known_by(table), &chars, dialect);
        let froms = update.from_clause.iter().flat_map(|from| &from.expressions);
        let named = froms.clone().find_map(|source| match source {
            Expression::Table(table) if known_as(table) == known_as(&update.table) => Some(&**table),
            _ => None,
        });
        let added = named.is_none().then(|| Expression::Table(Box::new(update.table.clone())));
        // polyglot gives every target as an expression, in `assignments`, once any is
        // qualified.
        let assignments = update.assignments.iter().map(|pair| Expression::Eq(Box::new(pair.clone())));
        let (others, given) = Reading::set(&assignments.collect::<Vec<_>>())?;
        let (mut set, mut values): (Vec<Identifier>, Vec<Expression>) = update.set.iter().cloned().unzip();
        set.extend(others);
        values.extend(given);
        let sources = added.into_iter().chain(froms.cloned()).collect();
        let (joins, condition) = (update.from_joins.clone(), update.where_clause.clone());
        let pieces =
            vec![(Some(synthetic(values, sources, joins, condition, update.with.clone())), Columns::Listed(set))];
        Some(Reading { table: Some(named.unwrap_or(&update.table)), mode: Mode::Contribute, own: true, pieces })
    }

    /// The reading of `delete`: one piece, the `SELECT` over its sources of a `NULL` for each of the
    /// target's `width` columns, whose rows it decides.
    pub fn of_delete(delete: &'a Delete, width: usize) -> Reading<'a> {
        let alias = delete.alias.clone().or_else(|| delete.table.alias.clone());
        let sources = std::iter::once(TableRef { alias, ..delete.table.clone() }).chain(delete.using.iter().cloned());
        let sources = sources.map(|source| Expression::Table(Box::new(source))).collect();
        let nulls = vec![Expression::Null(Null); width];
        let piece = synthetic(nulls, sources, delete.joins.clone(), delete.where_clause.clone(), delete.with.clone());
        let pieces = vec![(Some(piece), Columns::Listed(Vec::new()))];
        Reading { table: Some(&delete.table), mode: Mode::Contribute, own: true, pieces }
    }

    /// The reading of `merge`, the `MERGE` that `statement` is: a piece for its `ON`, as a `DELETE`'s
    /// over the target's `width` columns, then one for each `WHEN` clause, the `SELECT` of its
    /// values over the target and the source, where its condition holds, as [`Reading::action`]
    /// reads it; none where a clause names a target that is not a column.
    pub fn of_merge(statement: &'a Expression, merge: &Merge, width: usize) -> Option<Reading<'a>> {
        let Some(Expression::Table(table)) = get_merge_target(statement) else { return None };
        let with = match merge.with_.as_deref() {
            Some(Expression::With(with)) => Some((**with).clone()),
            _ => None,
        };
        let sources = vec![(*merge.this).clone(), (*merge.using).clone()];
        let nulls = vec![Expression::Null(Null); width];
        let condition = |on: &Option<Box<Expression>>| on.as_deref().map(|this| Where { this: this.clone() });
        let on = synthetic(nulls.clone(), sources.clone(), Vec::new(), condition(&merge.on), with.clone());
        let mut pieces = vec![(Some(on), Columns::Listed(Vec::new()))];
        let whens = match merge.whens.as_deref() {
            Some(Expression::Whens(whens)) => whens.expressions.as_slice(),
            _ => &[],
        };
        for clause in whens {
            let Expression::When(when) = clause else { continue };
            let (values, columns) = Reading::action(&when.then, &nulls)?;
            let piece = synthetic(values, sources.clone(), Vec::new(), condition(&when.condition), with.clone());
            pieces.push((Some(piece), columns));
        }
        Some(Reading { table: Some(&**table), mode: Mode::Contribute, own: true, pieces })
    }

    /// The columns that `assignments`, those of a `SET`, set, and their values; none where one sets
    /// no column.
    pub fn set(assignments: &[Expression]) -> Option<(Vec<Identifier>, Vec<Expression>)> {
        let pairs = assignments.iter().map(|assignment| match assignment {
            Expression::Eq(pair) => Some((assigned(&pair.left)?.clone(), pair.right.clone())),
            _ => None,
        });
        Some(pairs.collect::<Option<Vec<_>>>()?.into_iter().unzip())
    }

    /// The values that `action`, that of a `WHEN` clause, gives, with the columns that its `UPDATE
    /// SET` or its `INSERT` lists: none listed for an `INSERT` without a list, whose values follow
    /// the target's columns, nor for a `DELETE`, whose values are `nulls`, one for each column of
    /// the target. An action of another form, such as `UPDATE SET *` or `INSERT *`, whose columns
    /// would be the target's by name, has these values and its columns refused. None where it
    /// names a target that is not a column.
    pub fn action(action: &Expression, nulls: &[Expression]) -> Option<(Vec<Expression>, Columns)> {
        // polyglot gives an action as a tuple of its keyword and its lists, a `DELETE` as its
        // keyword alone.
        let Expression::Tuple(action) = action else { return Some((nulls.to_vec(), Columns::Listed(Vec::new()))) };
        let read = match action.expressions.as_slice() {
            [Expression::Var(keyword), Expression::Tuple(set)] if keyword.this.eq_ignore_ascii_case("update") => {
                let (named, values) = Reading::set(&set.expressions)?;
                (values, Columns::Listed(named))
            }
            [_, Expression::Tuple(named), Expression::Tuple(values)] => {
                let named = named.expressions.iter().map(assigned).collect::<Option<Vec<_>>>()?;
                (values.expressions.clone(), Columns::Listed(named.into_iter().cloned().collect()))
            }
            [_, Expression::Tuple(values)] => (values.expressions.clone(), Columns::Listed(Vec::new())),
            _ => {
                let detail = "a MERGE action of a form that the tool does not read".to_string();
                (nulls.to_vec(), Columns::Named(Err(Refusal::of(RefusalReason::NotAQuery, detail))))
            }
        };
        Some(read)
    }

    /// The reading of `query`: one piece, its own text, which writes the table of its `INTO`, in
    /// the `SELECT` or in the left branch of a set operation, if any; none for a statement that is
    /// no query, or an `INTO` that names no table.
    pub fn of_query(query: &'a Expression) -> Option<Reading<'a>> {
        let queries = matches!(
            query,
            Expression::Select(_)
                | Expression::Union(_)
                | Expression::Intersect(_)
                | Expression::Except(_)
                | Expression::Subquery(_)
        );
        let mut selects = query.dfs().filter(|_| queries).filter_map(Expression::as_select);
        let table = match selects.find_map(|select| select.into.as_ref()).map(|into| &into.this) {
            Some(Expression::Table(table)) => Some(&**table),
            Some(_) => return None,
            None => None,
        };
        let pieces = vec![(None, Columns::Named(Ok(None)))];
        queries.then_some(Reading { table, mode: Mode::Replace, own: false, pieces })
    }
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
    condition: Option<Where>,
    with: Option<With>,
) -> Expression {
    let mut select = Select::new();
    (select.expressions, select.joins, select.where_clause, select.with) = (values, joins, condition, with);
    select.from = Some(From { expressions: sources });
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
