// SPDX-License-Identifier: EUPL-1.2
//! The columns that a query names through the engine's scopes.

use polyglot_sql::ProjectionFact;
use polyglot_sql::expressions::{
    Cte, Expression, Identifier, Join, JoinKind, NamedWindow, Over, Select, Star, TableRef,
};
use polyglot_sql::scope::{Scope, SourceKind};
use polyglot_sql::traversal::{ExpressionWalk, get_merge_target};

use crate::engine::sql::Sql;
use crate::shared::name::{Name, RelationName, dotted};

/// The columns of the sources of `select`, as [`named`] gives them, each with the places
/// of the joins that merge it, as [`Sql::merge`] merges them.
pub fn joined<'a>(select: &'a Select, ctes: &[&'a Cte], sql: &Sql) -> Result<Vec<(Name, Vec<usize>)>, Option<String>> {
    let mut columns = Vec::new();
    for (at, source) in starred(select) {
        let named = source_columns(source, ctes, sql)?;
        let right = named.into_iter().collect::<Option<Vec<Name>>>().ok_or(None)?;
        match at {
            None => columns.extend(right.into_iter().map(|column| (column, Vec::new()))),
            Some(at) => sql.merge(&mut columns, right, at, &select.joins[at]),
        }
    }
    Ok(columns)
}

impl Sql<'_> {
    /// The names of the keys that the `USING` of `join` lists, in its order.
    pub fn using(&self, join: &Join) -> Vec<Name> {
        join.using.iter().filter_map(|key| self.name(key)).collect()
    }

    /// Adds to `columns`, those of the sources before `join`, the one at `at` of its `SELECT`, each
    /// with the places of the joins that merge it, those of `right`, what the join reads: a key
    /// that the join's `USING` names, or that its `NATURAL` finds on both its sides, once. A
    /// dialect whose `*` lists the merged keys first, as Snowflake's, puts a join's keys first, in
    /// the order of its `USING` or, for `NATURAL`, of its left side, then its left side's other
    /// columns, then its right side's; DuckDB keeps each key at its first place, and T-SQL merges
    /// none.
    pub fn merge(&self, columns: &mut Vec<(Name, Vec<usize>)>, right: Vec<Name>, at: usize, join: &Join) {
        let using = self.using(join);
        let keys = if natural(join) { &right } else { &using };
        let mut merged = Vec::new();
        for (column, joins) in columns.iter_mut() {
            if keys.contains(column) {
                joins.push(at);
                merged.push(column.clone());
            }
        }
        let rest = right.into_iter().filter(|column| !merged.contains(column));
        columns.extend(rest.map(|column| (column, Vec::new())));
        if self.dialect.keys_first() {
            columns.sort_by_key(|(column, joins)| (!joins.contains(&at), using.iter().position(|key| key == column)));
        }
    }

    /// The columns of `table`, as [`named`] gives them: those of the query of the CTE that it
    /// names, the innermost of `ctes`, those in scope, or its relation's, as the catalog spells
    /// them.
    pub fn of_table<'a>(&self, table: &'a TableRef, ctes: &[&'a Cte]) -> Result<Vec<Option<Name>>, Option<String>> {
        let Some(at) = ctes.iter().rposition(|cte| self.names_cte(table, &cte.alias)) else {
            let relation = self.relation(table).ok_or(None)?;
            let (_, columns) = self.columns(&relation).ok_or_else(|| Some(relation.to_string()))?;
            return Ok(columns.iter().cloned().map(Some).collect());
        };
        if ctes[at].columns.is_empty() { named(&ctes[at].this, &ctes[..at], self) } else { Err(None) }
    }

    /// The columns of what `star`, an item of the list of `select`, reads, under `ctes`: those of
    /// the one source that its qualifier names, as [`named`] gives them, or, unqualified, those of
    /// all its sources, as [`joined`] joins them. Unknown when it reaches an unnamed column.
    pub fn of_star<'a>(&self, star: &Star, select: &'a Select, ctes: &[&'a Cte]) -> Result<Vec<Name>, Option<String>> {
        let Some(qualifier) = &star.table else {
            return Ok(joined(select, ctes, self)?.into_iter().map(|(column, _)| column).collect());
        };
        let called = |(_, source): &(Option<usize>, &Expression)| {
            let alias = match source {
                Expression::Table(table) => Some(known_by(table)),
                Expression::Subquery(subquery) => subquery.alias.as_ref(),
                _ => None,
            };
            alias.is_some_and(|alias| self.one_name(alias, qualifier))
        };
        let (_, source) = starred(select).find(called).ok_or(None)?;
        named(source, ctes, self)?.into_iter().collect::<Option<Vec<Name>>>().ok_or(None)
    }

    /// `columns`, those that `star` reads, less those that it excludes, as it renames them.
    pub fn less_and_renamed(&self, star: &Star, mut columns: Vec<Name>) -> Vec<Option<Name>> {
        let name = |identifier| self.name(identifier);
        let excluded: Vec<Option<Name>> = star.except.iter().flatten().map(name).collect();
        columns.retain(|column| !excluded.iter().flatten().any(|other| other == column));
        columns.retain(|column| star.ilike.as_ref().is_none_or(|pattern| column.ilike(pattern)));
        let mut columns: Vec<Option<Name>> = columns.into_iter().map(Some).collect();
        for (old, new) in star.rename.iter().flatten() {
            let old = name(old);
            columns.iter_mut().filter(|column| **column == old).for_each(|column| *column = name(new));
        }
        columns
    }
}

/// The CTEs of the `WITH` of `query`, its own, and its left branch, where it is a set operation.
pub fn ctes_and_left(query: &Expression) -> (&[Cte], Option<&Expression>) {
    let (with, left) = match query {
        Expression::Select(select) => (&select.with, None),
        Expression::Union(set) => (&set.with, Some(&set.left)),
        Expression::Intersect(set) => (&set.with, Some(&set.left)),
        Expression::Except(set) => (&set.with, Some(&set.left)),
        _ => (&None, None),
    };
    (with.as_ref().map_or(&[], |with| &with.ctes), left)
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
        let (own, left) = ctes_and_left(query);
        ctes.extend(own);
        let Some(left) = left else { break };
        query = left;
    }
    match query {
        Expression::Select(select) => listed(select, &ctes, sql),
        Expression::Subquery(subquery) if subquery.column_aliases.is_empty() => named(&subquery.this, &ctes, sql),
        Expression::Table(table) if table.column_aliases.is_empty() => sql.of_table(table, &ctes),
        _ => Err(None),
    }
}

/// The columns of `source`, an item of a `FROM` or a join as [`sources`] gives it, under
/// `ctes`, read from `sql`: where the dialect tells them, a pivot's, those of what it reads but the
/// columns that its aggregate and its `FOR` read, then one for each value of its `IN`, as
/// [`Grammar::name_of_pivot_value`] names it; an unpivot's, those of what it reads but the columns
/// that its `IN` lists, then its name column and its value column, as Snowflake orders them.
/// Unknown for a pivot or an unpivot of another form, as one over another or with a list of
/// columns, for a value that names no column, and in any other dialect. Any other item's as
/// [`named`] gives them; `listed` names a qualified `*`'s by `named`, which a pivot's alias never
/// reaches.
pub fn source_columns(source: &Expression, ctes: &[&Cte], sql: &Sql) -> Result<Vec<Option<Name>>, Option<String>> {
    let column = |node: &Expression| name(node, sql);
    let removed: Vec<Option<Name>> = match (source, sql.dialect.pivots()) {
        (Expression::Pivot(pivot), true) => {
            let read = (&pivot.expressions[..], &pivot.fields[..], &pivot.alias_columns[..], &pivot.group, &pivot.this);
            let ([_], [Expression::In(for_in)], [], None, Expression::Table(_) | Expression::Subquery(_)) = read else {
                return Err(None);
            };
            let removed = pivot.expressions.iter().chain([&for_in.this]).flat_map(Expression::dfs).filter_map(column);
            removed.map(Some).collect()
        }
        (Expression::Unpivot(unpivot), true) => {
            let read = (&unpivot.alias_columns[..], &unpivot.this);
            let ([], Expression::Table(_) | Expression::Subquery(_)) = read else { return Err(None) };
            // An item of its `IN` is a column, which an alias after it does not rename.
            unpivot.columns.iter().filter_map(|item| item.dfs().find_map(column)).map(Some).collect()
        }
        (source, _) => return named(source, ctes, sql),
    };
    let added: Option<Vec<Name>> = added_columns(source, sql).and_then(|columns| columns.into_iter().collect());
    let mut columns = named(under_pivot(source), ctes, sql)?;
    columns.retain(|column| !removed.contains(column));
    columns.extend(added.ok_or(None)?.into_iter().map(Some));
    Ok(columns)
}

/// The columns that `source`, read from `sql`, adds to those of what it reads: a pivot's,
/// one for each value of its `IN`, as [`Grammar::name_of_pivot_value`] names it, where it has one
/// aggregate and one `IN`; an unpivot's name column and value column. None for a pivot of
/// another shape, and for any other expression.
pub fn added_columns(source: &Expression, sql: &Sql) -> Option<Vec<Option<Name>>> {
    match source {
        Expression::Pivot(pivot) => {
            let ([aggregate], [Expression::In(for_in)]) = (&pivot.expressions[..], &pivot.fields[..]) else {
                return None;
            };
            let of_value = |value| sql.dialect.name_of_pivot_value(value, aggregate, &sql.chars);
            Some(for_in.expressions.iter().map(of_value).collect())
        }
        Expression::Unpivot(unpivot) => Some(vec![sql.name(&unpivot.name_column), sql.name(&unpivot.value_column)]),
        _ => None,
    }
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
/// column, and a `*` gives those that [`Sql::of_star`] finds, less those that it excludes, as it
/// renames them.
fn listed<'a>(select: &'a Select, ctes: &[&'a Cte], sql: &Sql) -> Result<Vec<Option<Name>>, Option<String>> {
    let mut names = Vec::new();
    for expression in &select.expressions {
        match expression {
            Expression::Star(star) => names.extend(sql.less_and_renamed(star, sql.of_star(star, select, ctes)?)),
            expression => names.push(name(expression, sql)),
        }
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
    // polyglot-sql's scopes match a CTE's name ignoring ASCII case alone, in every dialect but
    // Snowflake.
    let cte = |table: &TableRef| ctes_in_scope(scope).any(|cte| sql.names_cte(table, &cte.alias));
    scope.sources.values().filter_map(move |source| match (&source.kind, under_pivot(&source.expression)) {
        (SourceKind::Table | SourceKind::DerivedTable, Expression::Table(table)) if !cte(table) => {
            Some((sql.name(known_by(table))?, sql.relation(table)?))
        }
        _ => None,
    })
}

/// The table that `statement`, a `MERGE`, fills, past its alias.
pub fn merged_into(statement: &Expression) -> Option<&TableRef> {
    match get_merge_target(statement) {
        Some(Expression::Table(table)) => Some(table),
        _ => None,
    }
}

/// The text by which the engine reports `table`: its parts, unquoted, joined by dots.
pub fn reported(table: &TableRef) -> String {
    let parts = [&table.catalog, &table.schema].into_iter().flatten().chain([&table.name]);
    dotted(parts.map(|part| part.name.as_str()))
}

/// Whether `projection`, one of the engine's analysis of a query, gives the output column `name`.
pub fn projected_as(projection: &ProjectionFact, name: &Name) -> bool {
    projection.name.as_deref().is_some_and(|text| name.reported_as(text))
}

/// Whether `table` is a name of one part, as a CTE's is.
pub fn of_one_part(table: &TableRef) -> bool {
    table.schema.is_none() && table.catalog.is_none()
}

/// The tables of one part that `query` names at any level, as a CTE is named.
pub fn tables_of_one_part(query: &Expression) -> Vec<&TableRef> {
    let tables = query.dfs().filter_map(|node| match node {
        Expression::Table(table) => Some(&**table),
        _ => None,
    });
    tables.filter(|table| of_one_part(table)).collect()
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

/// `query`, then the one that it holds in parentheses, or of which it takes a sample, and so on to the one
/// that holds none so.
pub fn parenthesized(query: &Expression) -> impl Iterator<Item = &Expression> {
    std::iter::successors(Some(query), |query| match query {
        Expression::Subquery(held) => Some(&held.this),
        Expression::Paren(held) => Some(&held.this),
        Expression::TableSample(held) => held.this.as_deref(),
        _ => None,
    })
}

/// `over`, then the window that it names among `windows`, those of its `SELECT`, and so on through
/// those that this one names: no more windows than there are, lest two that name each other never
/// end.
pub fn windows_named<'a>(over: &'a Over, windows: &'a [NamedWindow]) -> impl Iterator<Item = &'a Over> {
    let named = |over: &&Over| {
        let name = &over.window_name.as_ref()?.name;
        windows.iter().find(|window| window.name.name.eq_ignore_ascii_case(name)).map(|window| &window.spec)
    };
    std::iter::successors(Some(over), named).take(windows.len() + 1)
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
pub fn name(expression: &Expression, sql: &Sql) -> Option<Name> {
    match expression {
        Expression::Alias(alias) => sql.name(&alias.alias),
        Expression::Column(column) => sql.name(&column.name),
        _ => None,
    }
}
