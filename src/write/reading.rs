// SPDX-License-Identifier: EUPL-1.2
//! A write's statement read into pieces, each a `SELECT`, by its kind.

use std::slice::from_ref;

use polyglot_sql::expressions::{
    AlterViewAction, Column, CreateTable, Delete, Expression, From, Identifier, Insert, Join, JoinKind, Limit, Literal,
    Merge, Null, OnConflict, OrderBy, Ordered, Select, Subquery, TableRef, Tuple, Update, ViewColumn, When, Where,
    With,
};
use polyglot_sql::traversal::{ExpressionWalk, get_merge_target};

use crate::engine::query::Queries;
use crate::engine::sql::Sql;
use crate::engine::words::Words;
use crate::engine::workaround;
use crate::shared::name::{Name, RelationName};
use crate::shared::text::repeated;
use crate::write::{Mode, Unread, UnreadReason, Write};

/// The columns of a piece as its statement names them: a replace write's column list,
/// none where its query names them, or why the list is refused; or the identifiers of a
/// contribute write's list, which name columns of the target, every column for none.
pub enum Columns {
    Named(Result<Option<Vec<Name>>, Unread>),
    Listed(Vec<Identifier>),
}

impl Columns {
    /// The columns themselves: as a replace write names them; for a contribute write's list,
    /// parsed from `sql`, the target's columns that it names, as `known`, the target's columns,
    /// spells them, or as `sql` does when the target is unknown or lacks one; or, for no
    /// identifier, every column of the target, unknown with it. Refused when one does not read as a
    /// name, or is named twice.
    pub fn of_target(self, known: Option<&[Name]>, sql: &Sql) -> Result<Option<Vec<Name>>, Unread> {
        let identifiers = match self {
            Columns::Named(columns) => return columns,
            Columns::Listed(identifiers) => identifiers,
        };
        let unread = || Unread::of(UnreadReason::Invalid, "a column of its list does not read as a name");
        let named: Option<Vec<Name>> = identifiers.iter().map(|named| sql.name(named)).collect();
        let named = named.ok_or_else(unread)?;
        if let Some(name) = repeated(&named) {
            return Err(Unread::of(UnreadReason::Invalid, format!("the statement names {name} twice")));
        }
        if named.is_empty() {
            return Ok(known.map(<[Name]>::to_vec));
        }
        let spelled = |name| known.into_iter().flatten().find(|column| **column == name).cloned().unwrap_or(name);
        Ok(Some(named.into_iter().map(spelled).collect()))
    }
}

/// A write's statement read without the catalog: the table that it names as its target,
/// none for a query's; its mode; and each piece, its tree with its columns, and whether it
/// reads the target's own row.
pub struct Reading<'a> {
    pub table: Option<&'a TableRef>,
    pub mode: Mode,
    pub pieces: Vec<(Expression, Columns, bool)>,
}

impl<'a> Reading<'a> {
    /// The target as the statement, parsed from `sql`, names it, or, for a query, `given`, a
    /// request's; refused when there is neither, when the statement names another relation than
    /// `given`, or when it writes through a query, as [`Reading::through`] finds.
    pub fn target(&self, given: Option<&RelationName>, sql: &Sql) -> Result<RelationName, Unread> {
        if sql.dialect.writes_through_queries()
            && let Some(name) = self.through(sql)
        {
            let detail = format!("the statement writes through the query {name}, which the tool does not follow");
            return Err(Unread::of(UnreadReason::OtherTarget, detail));
        }
        let found = match self.table {
            None => given.cloned(),
            Some(table) => sql.relation(table).filter(|found| given.is_none_or(|given| given == found)),
        };
        let other = || given.map_or("a relation that reads".to_string(), ToString::to_string);
        let detail = || format!("the statement does not write {}", other());
        found.ok_or_else(|| Unread::of(UnreadReason::OtherTarget, detail()))
    }

    /// The name that the target of a statement that contributes, parsed from `sql`, shares with a CTE of the
    /// statement's own `WITH`, or with a derived table among the sources beside which it stands, if it does.
    pub fn through(&self, sql: &Sql) -> Option<Name> {
        let name = sql.name_alone(self.table.filter(|_| self.mode == Mode::Contribute)?)?;
        let mut held = self.pieces.iter().flat_map(|(tree, _, own)| {
            let ctes = Queries::with(tree).into_iter().flat_map(|with| &with.ctes).map(|cte| &cte.alias);
            let select = tree.as_select().filter(|_| *own);
            ctes.chain(select.map(Reading::derived).into_iter().flatten())
        });
        held.any(|alias| sql.name(alias).as_ref() == Some(&name)).then_some(name)
    }

    /// The aliases of the derived tables among the sources of `select`, those of a join in parentheses too.
    pub fn derived(select: &Select) -> Vec<&Identifier> {
        let froms = select.from.iter().flat_map(|from| &from.expressions);
        let mut pending: Vec<_> = froms.chain(select.joins.iter().map(|join| &join.this)).collect();
        let mut aliases = Vec::new();
        while let Some(source) = pending.pop() {
            match source {
                Expression::Subquery(held) => aliases.extend(&held.alias),
                source => pending.extend(source.children()),
            }
        }
        aliases
    }

    /// The first of `tables`, those that a statement parsed from `sql` reads, that `named`, its target, calls by its
    /// alias or by its name, as in T-SQL's `UPDATE a ... FROM t AS a`; none where none is.
    pub fn called<'t>(
        named: &TableRef,
        tables: impl IntoIterator<Item = &'t TableRef>,
        sql: &Sql,
    ) -> Option<&'t TableRef> {
        let known_as = |table: &TableRef| sql.name(table.alias.as_ref().unwrap_or(&table.name));
        tables.into_iter().find(|table| known_as(table) == known_as(named))
    }

    /// Whether `statement`, whose words are `words`, is a write, whether the tool reads its form or not: one that
    /// fills a table or a view from a query, or that changes or removes rows. Of a form that the parser leaves as it
    /// is written, the words say so, as [`Write::mode_by_words`] reads them, and an `AS` before its query.
    pub fn fills(statement: &Expression, words: &Words) -> bool {
        match statement {
            Expression::CreateView(_) | Expression::Update(_) | Expression::Delete(_) | Expression::Merge(_) => true,
            Expression::AlterView(view) => Reading::altered(&view.actions).is_some(),
            Expression::CreateTable(create) => create.as_select.is_some(),
            Expression::Insert(insert) => insert.query.is_some(),
            Expression::Raw(_) => words.outside(&["AS"]).is_some() && Write::mode_by_words(words).is_some(),
            query => query.as_select().is_some_and(|select| select.into.is_some()),
        }
    }

    /// The query that `actions`, those of an `ALTER VIEW`, give the view; none where none does.
    pub fn altered(actions: &[AlterViewAction]) -> Option<&Expression> {
        actions.iter().find_map(|action| match action {
            AlterViewAction::AsSelect(query) => Some(&**query),
            _ => None,
        })
    }

    /// The reading of a `CREATE VIEW` or an `ALTER VIEW` of the table `name`, parsed from `sql`:
    /// one piece, its `query`, onto its list, `columns`, if any.
    pub fn of_view(name: &'a TableRef, columns: &[ViewColumn], query: &Expression, sql: &Sql) -> Reading<'a> {
        let columns =
            workaround::view_columns(columns, name, sql).map_err(|text| Unread::of(UnreadReason::Invalid, text));
        Reading {
            table: Some(name),
            mode: Mode::Replace,
            pieces: vec![(query.clone(), Columns::Named(columns), false)],
        }
    }

    /// The reading of `create`, a `CREATE TABLE ... AS` parsed from `sql`: one piece, its query,
    /// onto its column list, if any; none for a `CREATE TABLE` without a query, or for one that [`with`] refuses.
    pub fn of_table(create: &'a CreateTable, sql: &Sql) -> Option<Reading<'a>> {
        let query = with(create.as_select.clone()?, create.with_cte.clone())?;
        let columns = create.columns.iter().map(|column| sql.name(&column.name));
        let columns = columns.collect::<Option<Vec<Name>>>().filter(|columns| !columns.is_empty());
        let pieces = vec![(query, Columns::Named(Ok(columns)), false)];
        Some(Reading { table: Some(&create.name), mode: Mode::Replace, pieces })
    }

    /// The reading of `insert`, parsed from `sql`, into a target of `width` columns: its query, onto its column
    /// list; then the rows of the target that its `REPLACE USING` removes, those whose keys the query gives; and
    /// what a conflict decides, as [`Reading::of_conflict`] reads it. None for an `INSERT` without a query or `BY
    /// NAME`, for one that [`with`] refuses, or whose `ON CONFLICT` sets what is not a column.
    pub fn of_insert(insert: &'a Insert, sql: &Sql, width: usize) -> Option<Reading<'a>> {
        let query = with(insert.query.clone().filter(|_| !insert.by_name)?, insert.with.clone())?;
        let mut pieces = vec![(query.clone(), Columns::Listed(insert.columns.clone()), false)];
        if !insert.replace_using.is_empty() {
            let table = Expression::Table(Box::new(insert.table.clone()));
            let join = paired(proposed(query.clone(), insert.columns.clone()), insert.replace_using.clone());
            pieces.push(Reading::deciding(width, |nulls| synthetic(nulls, vec![table], vec![join], None, None)));
        }
        if let Some(conflict) = Reading::conflict(insert) {
            pieces.extend(Reading::of_conflict((insert, query), conflict, sql)?);
        }
        Some(Reading { table: Some(&insert.table), mode: Mode::Contribute, pieces })
    }

    /// What `insert` says of a row whose key another has: its `ON CONFLICT`; one that names nothing for an `OR
    /// REPLACE` or an `OR IGNORE`; none where it says nothing of it.
    pub fn conflict(insert: &Insert) -> Option<OnConflict> {
        match insert.on_conflict.as_deref() {
            Some(Expression::OnConflict(conflict)) => Some(OnConflict::clone(conflict)),
            _ => insert.conflict_action.is_some().then(|| OnConflict {
                duplicate: None,
                expressions: Vec::new(),
                action: None,
                conflict_keys: None,
                index_predicate: None,
                constraint: None,
                where_: None,
            }),
        }
    }

    /// The pieces of `insert`, whose query is `query`, that `conflict` gives, each a `SELECT` over the rows proposed,
    /// joined by the columns that find a conflict: one that decides which rows come in; and, over the target too,
    /// where it changes those that it finds there, one of the values that it sets. In the place of a key that it does
    /// not name stands a form that nothing reads, and in that of these values too where nothing names the columns
    /// proposed. None where it sets what is not a column.
    pub fn of_conflict(
        (insert, query): (&Insert, Expression),
        conflict: OnConflict,
        sql: &Sql,
    ) -> Option<Vec<(Expression, Columns, bool)>> {
        let untold = Expression::OnConflict(Box::new(conflict.clone()));
        let filled = Reading::filled(insert, sql);
        let named = conflict.conflict_keys.is_some() && !filled.is_empty();
        let found = if named { Reading::finding(insert, &conflict, &filled, sql) } else { untold.clone() };
        let columns = filled.iter().map(|name| Identifier::new(name.to_string())).collect();
        let join = Join { on: Some(found), ..paired(proposed(query, columns), Vec::new()) };
        let nulls = vec![Expression::Null(Null); filled.len()];
        let mut decided = synthetic(nulls, Vec::new(), vec![join.clone()], None, None);
        if let Expression::Select(decided) = &mut decided {
            // Of two rows proposed that have one key, one comes in, as they come: some of them alone are kept.
            let one = Expression::Literal(Box::new(Literal::Number("1".to_string())));
            decided.limit = Some(Limit { this: one, percent: false, comments: Vec::new() });
        }
        let mut pieces = vec![(decided, Columns::Listed(insert.columns.clone()), false)];
        if let Some(Expression::Tuple(set)) = conflict.action.as_deref() {
            let (named, mut values) = Reading::set(&set.expressions)?;
            if filled.is_empty() {
                values.fill(untold);
            }
            let target = Expression::Table(Box::new(TableRef { alias: insert.alias.clone(), ..insert.table.clone() }));
            // After the first join, whose condition does not see it.
            let joins = vec![join, paired(target, Vec::new())];
            let condition = conflict.where_.map(|this| Where { this: *this });
            pieces.push((synthetic(values, Vec::new(), joins, condition, None), Columns::Listed(named), true));
        }
        Some(pieces)
    }

    /// The columns of a row that `insert` proposes, whose columns are `filled`, by which `conflict` finds another:
    /// those of its key, and of the condition of the index that this says; but for one of the target that the
    /// statement does not fill, whose default comes from no column.
    pub fn finding(insert: &Insert, conflict: &OnConflict, filled: &[Name], sql: &Sql) -> Expression {
        let known = sql.relation(&insert.table).and_then(|table| sql.columns(&table)).map(|(_, columns)| columns);
        let default = |column: &Identifier| {
            sql.name(column)
                .is_some_and(|name| !filled.contains(&name) && known.is_some_and(|known| known.contains(&name)))
        };
        let said = [&conflict.conflict_keys, &conflict.index_predicate].into_iter().flatten();
        let columns = said.flat_map(|said| said.dfs()).filter_map(assigned).filter(|column| !default(column));
        let columns = columns.map(|name| {
            let (name, table, trailing_comments, span) = (name.clone(), None, Vec::new(), None);
            Expression::Column(Box::new(Column {
                name,
                table,
                join_mark: false,
                trailing_comments,
                span,
                inferred_type: None,
            }))
        });
        Expression::Tuple(Box::new(Tuple { expressions: columns.collect() }))
    }

    /// The piece that only decides which rows its target keeps, all of whose `width` columns they are: what `over`
    /// makes of a `NULL` for each of these.
    pub fn deciding(width: usize, over: impl FnOnce(Vec<Expression>) -> Expression) -> (Expression, Columns, bool) {
        (over(vec![Expression::Null(Null); width]), Columns::Listed(Vec::new()), true)
    }

    /// The columns that `insert`, parsed from `sql`, fills, as [`Columns::of_target`] gives them; none where they
    /// are unknown or refused.
    pub fn filled(insert: &Insert, sql: &Sql) -> Vec<Name> {
        let known = sql.relation(&insert.table).and_then(|table| sql.columns(&table));
        let filled = Columns::Listed(insert.columns.clone()).of_target(known.map(|(_, columns)| columns), sql);
        filled.ok().flatten().unwrap_or_default()
    }

    /// The reading of `update`, parsed from `sql`: one piece, the `SELECT` of its values over its
    /// sources, its target among them, onto the columns that it sets; none where one of these is
    /// not a column.
    pub fn of_update(update: &'a Update, sql: &Sql) -> Option<Reading<'a>> {
        let froms = update.from_clause.iter().flat_map(|from| &from.expressions);
        let sources = froms.clone().chain(update.from_joins.iter().map(|join| &join.this));
        let named = Reading::called(&update.table, sources.filter_map(table), sql);
        let added = named.is_none().then(|| Expression::Table(Box::new(update.table.clone())));
        // polyglot gives every target as an expression, in `assignments`, once any is
        // qualified.
        let assignments = update.assignments.iter().map(|pair| Expression::Eq(Box::new(pair.clone())));
        let (others, given) = Reading::set(&assignments.collect::<Vec<_>>())?;
        let (mut set, mut values): (Vec<Identifier>, Vec<Expression>) = update.set.iter().cloned().unzip();
        set.extend(others);
        values.extend(given);
        // A target that is none of the sources is one more.
        let sources = added.into_iter().chain(froms.cloned()).collect();
        let (joins, condition) = (update.from_joins.clone(), update.where_clause.clone());
        let tree = synthetic(values, sources, joins, condition, update.with.clone());
        let pieces = vec![(tree, Columns::Listed(set), true)];
        Some(Reading { table: Some(named.unwrap_or(&update.table)), mode: Mode::Contribute, pieces })
    }

    /// The reading of `delete`, parsed from `sql`: one piece, the `SELECT` over its sources of a `NULL` for each of
    /// the target's `width` columns, whose rows it decides.
    pub fn of_delete(delete: &'a Delete, sql: &Sql, width: usize) -> Reading<'a> {
        let alias = delete.alias.clone().or_else(|| delete.table.alias.clone());
        let others = delete.using.iter().chain(delete.joins.iter().filter_map(|join| table(&join.this)));
        // T-SQL's `DELETE a FROM t JOIN u AS a` names its target apart from its sources.
        let named = delete.tables.first().and_then(|named| Reading::called(named, others, sql));
        let sources = std::iter::once(TableRef { alias, ..delete.table.clone() }).chain(delete.using.iter().cloned());
        let sources = sources.map(|source| Expression::Table(Box::new(source))).collect();
        let (joins, condition) = (delete.joins.clone(), delete.where_clause.clone());
        let piece = Reading::deciding(width, |nulls| synthetic(nulls, sources, joins, condition, delete.with.clone()));
        Reading { table: Some(named.unwrap_or(&delete.table)), mode: Mode::Contribute, pieces: vec![piece] }
    }

    /// The reading of `merge`, the `MERGE` that `statement` is: a piece for its `ON`, or for the keys of its
    /// `USING`, as a `DELETE`'s over the target's `width` columns; then one for each `WHEN` clause, the `SELECT`
    /// of its values, as [`Reading::action`] reads it, where [`Reading::waiting`] says; none where a clause names
    /// a target that is not a column.
    pub fn of_merge(statement: &'a Expression, merge: &Merge, width: usize) -> Option<Reading<'a>> {
        // Past its alias.
        let Some(Expression::Table(table)) = get_merge_target(statement) else { return None };
        let on = Reading::deciding(width, |nulls| Reading::over(merge, nulls, merge.on.as_deref().cloned()));
        let (nulls, mut pieces) = (vec![Expression::Null(Null); width], vec![on]);
        let clauses = merge.whens.iter().flat_map(|whens| whens.children());
        let whens = clauses.filter_map(|clause| if let Expression::When(when) = clause { Some(&**when) } else { None });
        let whens: Vec<&When> = whens.collect();
        for (at, when) in whens.iter().enumerate() {
            let (values, columns) = Reading::action(&when.then, &nulls)?;
            let condition = Reading::waiting(when, &whens[..at]);
            pieces.push((Reading::over(merge, values, Some(condition)), columns, true));
        }
        Some(Reading { table: Some(table), mode: Mode::Contribute, pieces })
    }

    /// The `SELECT` of `values` over the target and the source of `merge`, where `condition` holds or, without
    /// one, paired by the keys of its `USING`.
    pub fn over(merge: &Merge, values: Vec<Expression>, condition: Option<Expression>) -> Expression {
        let keys = merge.using_cond.iter().filter(|_| condition.is_none()).flat_map(|keys| keys.dfs());
        let join = paired((*merge.using).clone(), keys.filter_map(assigned).cloned().collect());
        let with =
            if let Some(Expression::With(with)) = merge.with_.as_deref() { Some((**with).clone()) } else { None };
        synthetic(values, vec![(*merge.this).clone()], vec![join], condition.map(|this| Where { this }), with)
    }

    /// The condition of `when`, a clause of a `MERGE`, after those of the ones `before` it, a `NULL` for one that
    /// waits for other rows, or has none: it runs where none of these holds.
    pub fn waiting(when: &When, before: &[&When]) -> Expression {
        let alike = |other: &When| (&other.matched, &other.source) == (&when.matched, &when.source);
        let conditions = before.iter().chain([&when]).map(|other| other.condition.as_deref().filter(|_| alike(other)));
        let expressions = conditions.map(|held| held.cloned().unwrap_or(Expression::Null(Null))).collect();
        Expression::Tuple(Box::new(Tuple { expressions }))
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
    /// the target; no column at all for a `DO NOTHING`. An action of another form, such as `UPDATE SET *`,
    /// `INSERT *` or DuckDB's bare `UPDATE`, whose columns would be the target's by name or by place, has
    /// these values and its columns refused. None where it names a target that is not a column.
    pub fn action(action: &Expression, nulls: &[Expression]) -> Option<(Vec<Expression>, Columns)> {
        // polyglot gives an action as a tuple of its keyword and its lists, or as its keyword alone.
        let parts = if let Expression::Tuple(action) = action { &action.expressions[..] } else { from_ref(action) };
        let Some(Expression::Var(keyword)) = parts.first() else { return None };
        let read = match (&*keyword.this.to_uppercase(), &parts[1..]) {
            ("DELETE", []) => (nulls.to_vec(), Columns::Listed(Vec::new())),
            ("DO NOTHING", []) => (Vec::new(), Columns::Named(Ok(Some(Vec::new())))),
            ("UPDATE", [Expression::Tuple(set)]) => {
                let (named, values) = Reading::set(&set.expressions)?;
                (values, Columns::Listed(named))
            }
            ("INSERT", [Expression::Tuple(named), Expression::Tuple(values)]) => {
                let named = named.expressions.iter().map(assigned).collect::<Option<Vec<_>>>()?;
                (values.expressions.clone(), Columns::Listed(named.into_iter().cloned().collect()))
            }
            ("INSERT", [Expression::Tuple(values)]) => (values.expressions.clone(), Columns::Listed(Vec::new())),
            _ => {
                let detail = "a MERGE action of a form that the tool does not read".to_string();
                (nulls.to_vec(), Columns::Named(Err(Unread::of(UnreadReason::NotAQuery, detail))))
            }
        };
        Some(read)
    }

    /// What `statement` gives back of the rows that it writes, by its `RETURNING` or its `OUTPUT`, and whether it
    /// puts it into a relation, as T-SQL's `OUTPUT ... INTO` does.
    pub fn returned(statement: &Expression) -> (Vec<&Expression>, bool) {
        let (returning, output) = match statement {
            Expression::Insert(insert) => (&insert.returning, &insert.output),
            Expression::Update(update) => (&update.returning, &update.output),
            Expression::Delete(delete) => (&delete.returning, &delete.output),
            Expression::Merge(merge) => {
                let Some(Expression::Returning(given)) = merge.returning.as_deref() else { return Default::default() };
                return (given.expressions.iter().collect(), given.into.is_some());
            }
            _ => return Default::default(),
        };
        let into = output.as_ref().is_some_and(|output| output.into_table.is_some());
        (returning.iter().chain(output.iter().flat_map(|output| &output.columns)).collect(), into)
    }

    /// What `statement` compares with the rows of its target to find those that an `ON CONFLICT` leaves or changes: its
    /// key, and the condition of the index that the key says.
    pub fn compared(statement: &Expression) -> impl Iterator<Item = Expression> {
        let conflict = if let Expression::Insert(insert) = statement { Reading::conflict(insert) } else { None };
        let said = conflict.into_iter().flat_map(|conflict| [conflict.conflict_keys, conflict.index_predicate]);
        said.flatten().map(|said| *said)
    }

    /// The reading with a piece more for what `statement`, parsed from `sql`, names beside its query: where it gives
    /// rows back, over the sources of its first piece, or over the target of an `INSERT`, after the CTEs of the
    /// statement; and what [`Reading::compared`] gives. As no column of the target comes from it, it is read as the
    /// key of an order.
    pub fn returning(mut self, statement: &Expression, sql: &Sql) -> Reading<'a> {
        let given = Reading::returned(statement).0.into_iter().filter(|given| !matches!(given, Expression::Star(_)));
        let expressions: Vec<_> = given.cloned().chain(Reading::compared(statement)).collect();
        let Some(target) = self.table.filter(|_| !expressions.is_empty()) else { return self };
        let (mut select, alias) = match (statement, self.pieces.first()) {
            (Expression::Insert(insert), _) => {
                (Select { with: insert.with.clone(), ..Select::default() }, Some(insert.alias.clone()))
            }
            (_, Some((Expression::Select(select), ..))) => (Select::clone(select), None),
            _ => Default::default(),
        };
        let named = sql.dialect.returned_aliases().iter().map(|name| Some(Identifier::new(*name)));
        let sources = named.chain(alias).map(|alias| Expression::Table(Box::new(TableRef { alias, ..target.clone() })));
        select.from.get_or_insert_with(|| From { expressions: Vec::new() }).expressions.extend(sources);
        (select.expressions, select.where_clause) = (Vec::new(), None);
        let key = Ordered::asc(Expression::Tuple(Box::new(Tuple { expressions })));
        select.order_by = Some(OrderBy { expressions: vec![key], siblings: false, comments: Vec::new() });
        self.pieces.push((Expression::Select(Box::new(select)), Columns::Named(Ok(Some(Vec::new()))), true));
        self
    }

    /// The reading of `query`: one piece, itself, which writes the table of its `INTO`, in
    /// the `SELECT` or in the left branch of a set operation, if any; none for a statement that is
    /// no query, or an `INTO` that names no table.
    pub fn of_query(query: &'a Expression) -> Option<Reading<'a>> {
        let queries = Queries::is(query);
        let mut selects = query.dfs().filter(|_| queries).filter_map(Expression::as_select);
        let table = match selects.find_map(|select| select.into.as_ref()).map(|into| &into.this) {
            Some(Expression::Table(table)) => Some(&**table),
            Some(_) => return None,
            None => None,
        };
        let pieces = vec![(query.clone(), Columns::Named(Ok(None)), false)];
        queries.then_some(Reading { table, mode: Mode::Replace, pieces })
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

/// The join with `source` by the columns `using`, whose rows a statement pairs with those of its target.
fn paired(source: Expression, using: Vec<Identifier>) -> Join {
    Join {
        this: source,
        on: None,
        using,
        kind: JoinKind::Inner,
        use_inner_keyword: false,
        use_outer_keyword: false,
        deferred_condition: false,
        join_hint: None,
        match_condition: None,
        pivots: Vec::new(),
        comments: Vec::new(),
        nesting_group: 0,
        directed: false,
        nearest: None,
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

/// The table that `source`, of a `FROM` or of a join, is, if it is one.
fn table(source: &Expression) -> Option<&TableRef> {
    if let Expression::Table(table) = source { Some(table) } else { None }
}

/// `query` under `with`, the `WITH` that its statement writes before it, if any, whose CTEs its own come after; none
/// where the tree of `query`, as that of an `UNPIVOT`, has no place for it.
fn with(mut query: Expression, with: Option<With>) -> Option<Expression> {
    let Some(mut with) = with else { return Some(query) };
    let own = match &mut query {
        Expression::Select(select) => &mut select.with,
        Expression::Union(set) => &mut set.with,
        Expression::Intersect(set) => &mut set.with,
        Expression::Except(set) => &mut set.with,
        Expression::Pivot(pivot) => &mut pivot.with,
        Expression::Subquery(held) => {
            held.this = self::with(std::mem::replace(&mut held.this, Expression::Null(Null)), Some(with))?;
            return Some(query);
        }
        _ => return None,
    };
    if let Some(own) = own.take() {
        with.recursive |= own.recursive;
        with.search = with.search.or(own.search);
        with.ctes.extend(own.ctes);
    }
    *own = Some(with);
    Some(query)
}

/// `query` as the source `excluded` of a synthetic `SELECT`, whose first columns `list` names: the rows that an
/// `INSERT` proposes.
fn proposed(query: Expression, list: Vec<Identifier>) -> Expression {
    let (column_aliases, alias) = (list, Some(Identifier::new("excluded")));
    Expression::Subquery(Box::new(Subquery {
        this: query,
        alias,
        column_aliases,
        alias_explicit_as: true,
        alias_keyword: None,
        order_by: None,
        limit: None,
        offset: None,
        distribute_by: None,
        sort_by: None,
        cluster_by: None,
        lateral: false,
        modifiers_inside: false,
        trailing_comments: Vec::new(),
        inferred_type: None,
    }))
}
