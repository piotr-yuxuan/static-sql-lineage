// SPDX-License-Identifier: EUPL-1.2
//! The columns that a query names through the engine's scopes.

use super::*;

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
pub fn joined<'a>(select: &'a Select, ctes: &[&'a Cte], sql: &Sql) -> Result<Vec<(Name, Vec<usize>)>, Option<String>> {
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
    let removed: Vec<Option<Name>> = match (source, sql.dialect) {
        (Expression::Pivot(pivot), Dialect::Snowflake) => {
            let read = (&pivot.expressions[..], &pivot.fields[..], &pivot.alias_columns[..], &pivot.group, &pivot.this);
            let ([_], [Expression::In(for_in)], [], None, Expression::Table(_) | Expression::Subquery(_)) = read else {
                return Err(None);
            };
            let removed = pivot.expressions.iter().chain([&for_in.this]).flat_map(Expression::dfs).filter_map(column);
            removed.map(Some).collect()
        }
        (Expression::Unpivot(unpivot), Dialect::Snowflake) => {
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
/// one for each value of its `IN`, as [`Name::of_pivot_value`] names it, where it has one
/// aggregate and one `IN`; an unpivot's name column and value column. None for a pivot of
/// another shape, and for any other expression.
pub fn added_columns(source: &Expression, sql: &Sql) -> Option<Vec<Option<Name>>> {
    match source {
        Expression::Pivot(pivot) => {
            let ([aggregate], [Expression::In(for_in)]) = (&pivot.expressions[..], &pivot.fields[..]) else {
                return None;
            };
            let of_value = |value| Name::of_pivot_value(value, aggregate, &sql.chars, sql.dialect);
            Some(for_in.expressions.iter().map(of_value).collect())
        }
        Expression::Unpivot(unpivot) => Some(vec![
            Name::of(&unpivot.name_column, &sql.chars, sql.dialect),
            Name::of(&unpivot.value_column, &sql.chars, sql.dialect),
        ]),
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
    // polyglot-sql's scopes match a CTE's name ignoring ASCII case alone, in every dialect but
    // Snowflake.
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
pub fn name(expression: &Expression, sql: &[char], dialect: Dialect) -> Option<Name> {
    match expression {
        Expression::Alias(alias) => Name::of(&alias.alias, sql, dialect),
        Expression::Column(column) => Name::of(&column.name, sql, dialect),
        _ => None,
    }
}
