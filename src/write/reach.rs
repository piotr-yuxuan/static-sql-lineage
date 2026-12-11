// SPDX-License-Identifier: EUPL-1.2
//! Where a write's clauses reach: [`Reach`], with the kinds and the paths of the write's edges.

use super::*;

/// The most reads that one search of routes follows, and the most paths that one reference
/// gives: past either, the reference's paths are unknown.
const ROUTES: usize = 1000;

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
    /// at the `SELECT` that opens it, as [`workaround::unplaced_selects`] finds it, the nearest
    /// before the first column, alias or relation name that its own scope, or its first
    /// branch's, writes, not inside parentheses that close before that name; each with its
    /// columns, as [`named`] gives them under the CTEs that its scope sees.
    pub fn of<'q>(sql: &Sql, query: &'q Expression, tree: Option<(&str, &Expression)>) -> Reach {
        let (chars, dialect, root) = (&sql.chars[..], sql.dialect, sql.dialect.scope(query));
        let all = scopes(&root, chars, dialect);
        // A piece without a step has no scope but its root: its statement is neither scoped
        // nor tokenized for steps.
        let tree = tree.filter(|_| all.len() > 1);
        let tree = tree.map(|(text, tree)| (Sql::of(text, sql.catalog, dialect, sql.defaults), dialect.scope(tree)));
        let statement = tree.as_ref().map_or(sql, |(statement, _)| statement);
        let tokens = LazyCell::new(|| dialect.tokens(&String::from_iter(&statement.chars)).unwrap_or_default());
        let starts = Place::starts(&statement.chars);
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
                workaround::unplaced_values(&listed, &path, &tokens)
                    .or(first_name(written).and_then(|at| workaround::unplaced_selects(&tokens, at)))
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
            Some(dialect.scope(&query))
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
    /// function or another CTE. A use in a subquery reaches what the subquery's holder
    /// does.
    pub fn rows(&self, path: &str, context: ColumnUseContext) -> Option<Vec<usize>> {
        // A step of a CTE that the outermost query reads first, then of derived tables and branches.
        let placed = scope_steps(path).enumerate().all(|(at, step)| match step {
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
