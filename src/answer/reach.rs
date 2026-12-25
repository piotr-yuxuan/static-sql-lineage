// SPDX-License-Identifier: EUPL-1.2
//! Where a write's clauses reach: [`Reach`], with the kinds and the paths of the write's edges.

use polyglot_sql::expressions::{Cte, Expression, JoinKind, Over, TableRef};
use polyglot_sql::scope::{Scope, SourceKind};
use polyglot_sql::traversal::ExpressionWalk;
use polyglot_sql::validation::ValidationSchema;
use polyglot_sql::{ColumnReferenceFact, ColumnUseContext, LineageNode, QueryAnalysis, ReferenceConfidence};

use crate::answer::{Gap, GapReason, Kind, Query};
use crate::engine::grammar::tail;
use crate::engine::known::Known;
use crate::engine::naming::{ctes_and_left, joined, merges_keys, parenthesized, query_of, tables_of_one_part};
use crate::engine::scoped::{ClauseUse, ScopeKind, ScopePath, Scoped, in_scope, same};
use crate::engine::sql::Sql;
use crate::engine::workaround;
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};

/// Where a subquery sits in the `SELECT` that holds it: in a clause, whose uses have the
/// context it gives; in the select list of the outermost query or of one of its
/// branches, at an output column's index; or in that of a CTE or a derived table, whose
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

/// One reading of a query, from the engine's scopes, built once: the query; the paths of the scopes whose `ORDER BY` is known to decide which rows they keep, as
/// [`Reach::by_order`] gives them; whether it holds an `INTERSECT` or an `EXCEPT`; which CTEs of
/// its outermost `WITH` that query reads, directly or through others of that `WITH`; the holders of
/// its subqueries; the keys that its joins merge, if their sides are told; and, once
/// [`Reach::with_outputs`] gives them, the indices of its output columns, the engine's lineage of
/// each, where the write needs it, and the scopes of the query prepared for paths, where its answer
/// gives them.
pub struct Reach<'q> {
    pub query: &'q Query<'q>,
    ordered: Vec<ScopePath>,
    filtering: bool,
    read: Vec<usize>,
    pub order: Vec<usize>,
    holders: Vec<(ScopePath, Option<Holder>)>,
    keys: Option<Vec<Key>>,
    engine_lineage: Vec<Option<LineageNode>>,
    pub scoped: Option<Scope>,
}

/// A reference of the engine to a column that a query reads, and the index of an output column that
/// it reaches: with its kind, where it gives the value of that column's projection; or the use that
/// it is of, whose clause decides the column's rows.
pub struct Reaching<'a> {
    pub index: usize,
    pub reference: &'a ColumnReferenceFact,
    pub value: Option<Kind>,
    pub used: Option<ClauseUse<'a>>,
}

impl<'q> Reach<'q> {
    /// The reach of the clauses of `query`, before the places of its output columns are known: the
    /// holders of its subqueries, as [`Reach::holders`] finds them, and the keys that its joins
    /// merge against the catalog, as [`Reach::keys`] finds them. A CTE is matched by its name under
    /// the dialect.
    pub fn of(query: &'q Query<'q>) -> Reach<'q> {
        let (sql, tree, all) = (query.sql, query.tree, query.scopes);
        // The CTEs of the outermost `WITH`, in its order, which the engine's scopes number.
        let ctes: Vec<&Cte> = ctes_and_left(tree).0.iter().collect();
        let holders = Reach::holders(all, sql);
        let keys = Reach::keys(all, &ctes, sql);
        let filtering = tree.dfs().any(|node| matches!(node, Expression::Intersect(_) | Expression::Except(_)));
        let read = Reach::ctes_read(tree, &ctes, sql);
        let ordered = Reach::by_order(all, tree);
        let (order, engine_lineage, scoped) = (Vec::new(), Vec::new(), None);
        Reach { query, ordered, filtering, read, order, holders, keys, engine_lineage, scoped }
    }

    /// Each subquery of the query whose scopes `all` lists, parsed from `sql`, that no
    /// subquery holds, by the scope path that the engine gives it, with its holder; none
    /// for one that the engine numbers otherwise, or that follows a `*` in its select
    /// list, where its index would count the `*` as one. The engine numbers the subqueries
    /// of a `SELECT` by its `collect_subqueries`: the fields that hold them, in the order
    /// of its struct, each walked by `walk_in_scope`, finding a `Subquery` with no alias,
    /// the query of `EXISTS` and of `IN`, and that of `ANY` and `ALL` twice, as a
    /// quantifier's and as a `Subquery`; [`workaround::listed_holders`],
    /// [`workaround::clause_holders`], [`workaround::later_clause_holders`],
    /// [`workaround::subqueries_held`] and [`workaround::holders_at`] copy that numbering.
    pub fn holders(all: &[Scoped], sql: &Sql) -> Vec<(ScopePath, Option<Holder>)> {
        let mut found = Vec::new();
        for Scoped { path, scope, owner } in all {
            let Expression::Select(select) = query_of(scope) else { continue };
            if path.steps().any(|(_, kind, _)| [ScopeKind::Subquery, ScopeKind::TableFunction].contains(&kind)) {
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
    pub fn keys(all: &[Scoped], ctes: &[&Cte], sql: &Sql) -> Option<Vec<Key>> {
        let mut keys = Vec::new();
        for Scoped { path, scope, owner } in all {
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

    /// Which of `ctes`, the CTEs of the outermost `WITH` of `query`, parsed from `sql`, that query
    /// reads, directly or through others of them.
    pub fn ctes_read(query: &Expression, ctes: &[&Cte], sql: &Sql) -> Vec<usize> {
        // What the outermost query reads outside its CTEs' bodies, then what each CTE
        // that it reads reads.
        let mut pending = tables_of_one_part(query);
        for name in ctes.iter().flat_map(|cte| tables_of_one_part(&cte.this)) {
            let read = |other: &&TableRef| sql.one_name(&other.name, &name.name);
            if let Some(at) = pending.iter().position(read) {
                pending.swap_remove(at);
            }
        }
        let mut read = Vec::new();
        while let Some(name) = pending.pop() {
            let cte = ctes.iter().position(|cte| sql.names_cte(name, &cte.alias));
            if let Some(at) = cte.filter(|at| !read.contains(at)) {
                read.push(at);
                pending.extend(tables_of_one_part(&ctes[at].this));
            }
        }
        read
    }

    /// Whether `query` keeps some of its rows alone, by their order: one under a limit, as [`tail`]
    /// says, or a `SELECT` with a `DISTINCT ON`, which keeps the first row of each value of its keys.
    pub fn kept(query: &Expression) -> bool {
        let chosen = matches!(query, Expression::Select(select) if select.distinct_on.is_some());
        chosen || tail(query).1
    }

    /// Whether `query` is a `SELECT` that numbers the rows that it reads as they come: by a
    /// `ROW_NUMBER` over a window whose own order, or that of a window that it names, directly or
    /// through others, reads no column but in a subquery, as T-SQL's `ORDER BY (SELECT NULL)`.
    pub fn numbered(query: &Expression) -> bool {
        let Expression::Select(select) = query else { return false };
        let windows = select.windows.as_deref().unwrap_or_default();
        let named = |over: &&Over| {
            let name = &over.window_name.as_ref()?.name;
            windows.iter().find(|window| window.name.name.eq_ignore_ascii_case(name)).map(|window| &window.spec)
        };
        in_scope(query).any(|node| {
            let Expression::WindowFunction(window) = node else { return false };
            // No more windows than there are, lest two that name each other never end.
            let overs = std::iter::successors(Some(&window.over), named).take(windows.len() + 1);
            let mut keys = overs.flat_map(|over| &over.order_by).flat_map(|key| in_scope(&key.this));
            matches!(window.this, Expression::RowNumber(_)) && !keys.any(|node| matches!(node, Expression::Column(_)))
        })
    }

    /// The scope among `all`, a query's, whose query `query` is, or holds in parentheses; none for a
    /// query to which the engine gives no scope, as one in `VALUES`.
    pub fn scope_of<'a>(all: &'a [Scoped<'q>], query: &Expression) -> Option<&'a Scoped<'q>> {
        let own = |scoped: &Scoped, query| parenthesized(query_of(scoped.scope)).any(|other| same(other, query));
        all.iter().find(|scoped| parenthesized(query).any(|query| own(scoped, query)))
    }

    /// The paths of the scopes among `all`, those of the query `tree`, whose `ORDER BY` decides which
    /// rows they keep: each whose own query is [`Reach::kept`], or parentheses around it, unless these
    /// order its rows anew. The engine leaves those of a derived table out of its scope.
    pub fn by_order(all: &[Scoped<'q>], tree: &Expression) -> Vec<ScopePath> {
        let held = |query: &&Expression| matches!(query, Expression::Subquery(_)) && tail(query) == (false, true);
        let own = |scoped: &&Scoped| Reach::kept(parenthesized(query_of(scoped.scope)).last().expect("a query"));
        let around = tree.dfs().filter(held).filter_map(|query| Reach::scope_of(all, query));
        all.iter().filter(own).chain(around).map(|scoped| scoped.path.clone()).collect()
    }

    /// Whether `reader` reads the rows of `given` in the order in which it gives them: it holds that
    /// derived table or that branch, or names that CTE. Nothing reads so a subquery, whose clause
    /// reads no order, nor the outermost query.
    pub fn reads(&self, reader: &Scoped, given: &Scoped) -> bool {
        let named = |node: &Expression, cte: &Cte| matches!(node, Expression::Table(table) if self.query.sql.names_cte(table, &cte.alias));
        match (given.path.steps().next_back(), &given.scope.expression) {
            (Some((_, ScopeKind::Cte, _)), Expression::Cte(cte)) => {
                parenthesized(query_of(reader.scope)).flat_map(in_scope).any(|node| named(node, cte))
            }
            (None | Some((_, ScopeKind::Subquery, _)), _) => false,
            (Some((holder, ..)), _) => reader.path == holder,
        }
    }

    /// The scopes that read the rows of the scope at `path` in their order, as [`Reach::reads`] says,
    /// directly or through others.
    pub fn readers(&self, path: &ScopePath) -> Vec<&Scoped<'q>> {
        let all = self.query.scopes;
        let mut found: Vec<&Scoped> = all.iter().filter(|scoped| scoped.path == *path).collect();
        let mut read = 0;
        while let Some(given) = found.get(read).copied() {
            let new = |reader: &&Scoped| !found.iter().any(|other| other.path == reader.path);
            let next: Vec<&Scoped> = all.iter().filter(new).filter(|reader| self.reads(reader, given)).collect();
            found.extend(next);
            read += 1;
        }
        found.split_off(1.min(found.len()))
    }

    /// Whether the order in which the scope at `path`, not one of [`Reach::by_order`], gives its rows
    /// may decide which are kept: by a query that is [`Reach::kept`], or [`Reach::numbered`], by whose
    /// numbers rows may be kept, and that is one of its [`Reach::readers`], or has no scope, so that
    /// what it reads is not known; or by parentheses around its own query, which order them anew.
    pub fn kept_onwards(&self, path: &ScopePath) -> bool {
        let readers = self.readers(path);
        let mut keeping = self.query.tree.dfs().filter(|query| Reach::kept(query) || Reach::numbered(query));
        keeping.any(|query| match Reach::scope_of(self.query.scopes, query) {
            Some(scoped) if scoped.path == *path => Reach::kept(query),
            Some(scoped) => readers.iter().any(|reader| reader.path == scoped.path),
            None => true,
        })
    }

    /// This reach with the indices of the output columns, whose projections `order` gives,
    /// and the engine's lineage of each against `schema`, as [`workaround::lineages`] reads
    /// it from the text that the engine reads for the query's; none where the engine
    /// gives none; where [`Reach::gated`] says so, and for no other. Where its steps are read, and
    /// it has one: the scopes of the query that the engine reads, the query itself where that
    /// text is its own, prepared once, as [`Grammar::prepared`] does.
    pub fn with_outputs(mut self, order: &[usize], schema: &ValidationSchema) -> Reach<'q> {
        let (sql, dialect) = (self.query.sql.text, self.query.sql.dialect);
        self.order = order.to_vec();
        let (gated, paths) = (self.gated(), self.query.steps.iter().flatten().next().is_some());
        if !gated && !paths {
            return self;
        }
        let (text, polyglot) = (dialect.polyglot_text(sql), dialect.polyglot());
        let schema = dialect.mapped(schema);
        let read = (gated || text != sql).then(|| dialect.query(&text).ok().flatten()).flatten();
        let prepared = if text == sql { Some(self.query.tree) } else { read.as_ref() };
        self.scoped = prepared.filter(|_| paths).and_then(|query| dialect.prepared(query, &schema));
        // The engine's lineage only where the rules take it.
        self.engine_lineage = workaround::lineages(read.as_ref(), order.iter().filter(|_| gated), &schema, polyglot);
        self
    }

    /// Whether the rules take the engine's lineage of the output columns: the query holds an
    /// `INTERSECT` or an `EXCEPT`, a key that a join merges, or a subquery in a CTE's or a derived
    /// table's select list, as its holders say.
    pub fn gated(&self) -> bool {
        let held = self.holders.iter().any(|(_, holder)| matches!(holder, Some(Holder::Column(..))));
        self.filtering || held || self.keys.as_ref().is_some_and(|keys| !keys.is_empty())
    }

    /// Each reference of the engine's `analysis` of the query to an output column that it reaches:
    /// those upstream of each projection, whose indices `order` gives, but a constant's; and those
    /// of each use, to each column whose rows [`Reach::rows`] says that it decides. Then the gap of
    /// each use whose reach cannot be placed.
    pub fn references<'a>(&self, analysis: &'a QueryAnalysis) -> (Vec<Reaching<'a>>, Vec<Gap>) {
        let (mut found, mut gaps) = (Vec::new(), Vec::new());
        for (index, &at) in self.order.iter().enumerate() {
            for reference in &analysis.projections[at].upstream {
                let value = reference.path_transform_kind.and_then(Kind::of);
                found.extend(value.map(|kind| Reaching { index, reference, value: Some(kind), used: None }));
            }
        }
        for use_ in &analysis.column_uses {
            let (path, expression) = (ScopePath::read(&use_.scope_path), use_.expression_path.as_str());
            let Some(indices) = self.rows(&path, use_.context) else {
                let detail = format!("{:?} at {}: {}", use_.context, path, use_.expression_sql);
                gaps.push(Gap::of(GapReason::UnattributedUse, None, detail));
                continue;
            };
            found.extend(
                indices.into_iter().flat_map(|index| use_.references.iter().map(move |used| (index, used))).map(
                    |(index, used)| {
                        let at = used.span.map(|span| span.start);
                        let clause_use = ClauseUse { path: path.clone(), at, expression };
                        Reaching { index, reference: &used.reference, value: None, used: Some(clause_use) }
                    },
                ),
            );
        }
        (found, gaps)
    }

    /// The indices of the output columns whose rows a use of `context` in the scope at
    /// `path` decides; none when where it reaches cannot be placed. An `ORDER BY` decides
    /// rows only where they are kept by their order; where others may keep them so, as
    /// [`Reach::kept_onwards`] finds, it depends on the database, and where it reaches cannot be
    /// placed. A clause that decides rows reaches
    /// every output column where [`Reach::reads_all`] says so, and a use in a subquery reaches what
    /// the subquery's holder does, as [`Reach::subquery_rows`] finds it.
    pub fn rows(&self, path: &ScopePath, context: ColumnUseContext) -> Option<Vec<usize>> {
        match context {
            // The engine counts these in the upstream of the projection that holds them.
            ColumnUseContext::WindowPartition
            | ColumnUseContext::WindowOrder
            | ColumnUseContext::WindowFrame
            | ColumnUseContext::AggregateOrder => Some(Vec::new()),
            ColumnUseContext::Order if !self.ordered.contains(path) => (!self.kept_onwards(path)).then(Vec::new),
            _ => match path.subquery() {
                Some(subquery) => self.subquery_rows(&subquery),
                None => self.reads_all(path).then(|| (0..self.order.len()).collect()),
            },
        }
    }

    /// Whether the rows of the scope at `path`, in no subquery, are those of every output column:
    /// the outermost query's, its derived tables' and its branches', and those of a CTE of its
    /// outermost `WITH` that it reads; not a table function's or another CTE's.
    pub fn reads_all(&self, path: &ScopePath) -> bool {
        // A step of a CTE that the outermost query reads first, then of derived tables and
        // branches.
        path.steps().enumerate().all(|(at, (_, kind, index))| match kind {
            ScopeKind::Cte => at == 0 && self.read.contains(&index),
            kind => [ScopeKind::DerivedTable, ScopeKind::Branch].contains(&kind),
        })
    }

    /// The indices of the output columns whose rows a use in the subquery at `path`, whose
    /// parent is in none, decides, by the subquery's holder: what a use of its clause in the
    /// parent's scope decides; the output
    /// column at its index in the select list of the outermost query or a branch; the output
    /// columns whose lineage passes through its column in the select list of a CTE or a
    /// derived table, as [`workaround::passing_through`] finds them.
    pub fn subquery_rows(&self, path: &ScopePath) -> Option<Vec<usize>> {
        let (_, holder) = self.holders.iter().find(|(held, _)| held == path)?;
        match holder.as_ref()? {
            Holder::Clause(context) => self.rows(&path.holder()?, *context),
            Holder::Output(index) => Some(vec![*index]),
            Holder::Column(source, column) => {
                workaround::passing_through(&self.engine_lineage, self.order.len(), source, column)
            }
        }
    }

    /// The column, reported as `column`, of the one known relation that the query reads and that
    /// the engine reports as `source`: none for a relation unknown to the catalog, whose
    /// gap says it; the engine's text when it names no such column, or several.
    pub fn end(&self, source: &str, column: &str, catalog: &dyn Known) -> Result<Option<End>, String> {
        let unresolved = || format!("{source}.{column}");
        let mut read = self.query.relations.iter().filter(|relation| relation.reported_as(source));
        let relation = read.next().ok_or_else(unresolved)?;
        if read.any(|other| other != relation) {
            return Err(unresolved());
        }
        let Some((known, columns)) = catalog.get(relation) else { return Ok(None) };
        let mut columns = columns.iter().filter(|known| known.reported_as(column));
        match (columns.next(), columns.next()) {
            (Some(column), None) => Ok(Some(End { relation: known.clone(), column: column.clone() })),
            _ => Err(unresolved()),
        }
    }

    /// The end that `reference` reads: the column, reported as the reference's, of the one known
    /// relation that the query reads and that is reported as its source. None for a relation
    /// unknown to the catalog, whose gap says it; the engine's text for a reference that resolves
    /// to no such column, or several; and, for one of `folded`, the columns that the engine reaches
    /// by folding case, each with the name that reaches it, never an end but a text that names both
    /// (row `columns_apart_by_case`).
    pub fn end_of(
        &self,
        reference: &ColumnReferenceFact,
        catalog: &dyn Known,
        folded: &[(End, Name)],
    ) -> Result<Option<End>, String> {
        let source = reference.source_name.as_deref().unwrap_or_default();
        if reference.confidence != ReferenceConfidence::Resolved || reference.source_kind != SourceKind::Table {
            return Err(format!("{source}.{}", reference.column));
        }
        let parent = self.end(source, &reference.column, catalog)?;
        match parent.as_ref().and_then(|parent| folded.iter().find(|(end, _)| end == parent)) {
            Some((parent, name)) => Err(format!("{name}, which names {parent} only by folding case")),
            None => Ok(parent),
        }
    }

    /// The kind with which a projection's reference of `kind`, from `parent`, reaches the
    /// output column at `index`, by the engine's lineage of that column where the write
    /// needs it, as [`workaround::lineage_kind`] walks it: the weaker of its own and that
    /// of its path, rows through the filtering branch of an `INTERSECT` or an `EXCEPT`, as
    /// [`workaround::filtering_kind`] gives them. For a key that a join merges, in the
    /// outermost `SELECT` or the CTE or derived table whose step the lineage names, the
    /// path gives the kind of the side that it comes through, and its steps' own
    /// expressions stand for the reference's kind, which the engine takes from the merge's
    /// `COALESCE`, as [`workaround::merged_at`], [`workaround::sides_of`],
    /// [`workaround::own_kind`] and [`workaround::side_kind`] read them. None where the
    /// lineage does not say, such as for a key merged across more than two sources, or
    /// whose right side the lineage does not tell from its left.
    pub fn kind(&self, index: usize, parent: &End, kind: Kind, catalog: &dyn Known) -> Option<Kind> {
        let keys = self.keys.as_ref()?;
        let Some(step) = self.engine_lineage.get(index) else { return Some(kind) };
        let step = step.as_ref()?;
        let leaf = |node: &LineageNode| match (&node.source_kind, &node.expression) {
            (SourceKind::Table, Expression::Column(column)) => {
                self.end(&node.source_name, &column.name.name, catalog).ok().flatten()
            }
            _ => None,
        };
        workaround::lineage_kind(step, keys, kind, |node| leaf(node).as_ref() == Some(parent))
    }
}

/// Whether the branch at `branch` of the set operation that is the scope `set` filters
/// its rows: the second of an `INTERSECT` or an `EXCEPT`.
pub fn filters(set: &Scope, branch: usize) -> bool {
    branch == 1 && matches!(query_of(set), Expression::Intersect(_) | Expression::Except(_))
}
