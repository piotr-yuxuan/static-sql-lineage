// SPDX-License-Identifier: EUPL-1.2
//! Where a write's clauses reach: [`Reach`], with the kinds and the paths of the write's edges.

use polyglot_sql::expressions::{Cte, Expression, Null, TableRef};
use polyglot_sql::lineage::expand_cte_stars;
use polyglot_sql::optimizer::{QualifyColumnsOptions, QualifyTablesOptions, qualify_columns, qualify_tables};
use polyglot_sql::schema::MappingSchema;
use polyglot_sql::scope::{Scope, SourceKind};
use polyglot_sql::traversal::{ExpressionWalk, transform_all};
use polyglot_sql::validation::{ValidationSchema, mapping_schema_from_validation_schema_with_dialect};
use polyglot_sql::{ColumnReferenceFact, ColumnUseContext, LineageNode, QueryAnalysis, ReferenceConfidence};

use crate::answer::{Gap, GapReason};
use crate::edge::Kind;
use crate::engine::grammar::Grammar;
use crate::engine::known::Known;
use crate::engine::naming::{ctes_and_left, of_one_part, query_of};
use crate::engine::scoped::{ScopeKind, ScopePath, Scoped};
use crate::engine::sql::Sql;
use crate::engine::workaround;
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};
use crate::write::{Clause, ClauseUse, Holder, Key, Location, SETS, Step, Write};

/// One reading of the query of a piece of a write, from the engine's scopes, built once:
/// the relations that it reads; whether a `SELECT` of it is under a limit; the paths of the
/// scopes whose `ORDER BY` is known to decide which rows they keep, as [`Reach::by_order`]
/// gives them; whether it holds an `INTERSECT` or an `EXCEPT`;
/// which CTEs of its outermost `WITH` that query reads, directly or through others of that
/// `WITH`; the holders of its subqueries; the keys that its joins merge, if their sides are
/// told; its steps, in the order of their places; and, once
/// [`Reach::with_outputs`] gives them, the indices of its output columns, the engine's
/// lineage of each, where the write needs it, and the scopes of the query prepared for
/// paths, where its answer gives them.
pub struct Reach {
    pub relations: Vec<RelationName>,
    limited: bool,
    ordered: Vec<ScopePath>,
    filtering: bool,
    read: Vec<usize>,
    pub order: Vec<usize>,
    holders: Vec<(ScopePath, Option<Holder>)>,
    keys: Option<Vec<Key>>,
    pub steps: Option<Vec<Step>>,
    engine_lineage: Vec<Option<LineageNode>>,
    pub(super) scoped: Option<Scope>,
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

impl Reach {
    /// The reach of the clauses of `query`, parsed from `sql`, a piece's, before its output
    /// columns are known: its relations, as [`Write::relations`] finds them, the holders of
    /// its subqueries, as [`Write::holders`] finds them, and the keys that its joins merge
    /// against the catalog, as [`Write::keys`] finds them, all three from the one reading of
    /// its scopes. A CTE is matched by its name under the dialect. Its steps are read from
    /// `tree`, the piece's tree in the text of its statement, whose scopes are the piece's
    /// path for path, else from its own scopes, as [`Step::of_scopes`] gives them; none where the
    /// answer is not `full`.
    pub fn of(sql: &Sql, query: &Expression, tree: Option<(&str, &Expression)>, full: bool) -> Reach {
        let root = sql.dialect.scope(query);
        let all = Scoped::all(&root, Some(sql));
        let steps = full.then(|| match tree {
            // A piece without a step has no scope but its root: its statement is not scoped.
            Some((text, tree)) if all.len() > 1 => {
                let statement = Sql::of(text, sql.dialect, sql.defaults, sql.catalog);
                Step::of_scopes(&Scoped::all(&sql.dialect.scope(tree), Some(&statement)), &statement)
            }
            _ => Step::of_scopes(&all, sql),
        });
        let relations = Write::relations(&all, sql, query);
        // The CTEs of the outermost `WITH`, in its order, which the engine's scopes number.
        let ctes: Vec<&Cte> = ctes_and_left(query).0.iter().collect();
        let holders = Write::holders(&all, sql);
        let keys = Write::keys(&all, &ctes, sql);
        let filtering = query.dfs().any(|node| matches!(node, Expression::Intersect(_) | Expression::Except(_)));
        let read = Reach::ctes_read(query, &ctes, sql);
        let selects = |node: &&Expression| matches!(node, Expression::Select(_));
        let limited = Reach::limited(query) || query.dfs().filter(selects).any(Reach::limited);
        let ordered = Reach::by_order(&all, Reach::limited(query));
        let (order, engine_lineage, scoped) = (Vec::new(), Vec::new(), None);
        Reach { relations, limited, ordered, filtering, read, order, holders, keys, steps, engine_lineage, scoped }
    }

    /// Whether `query` keeps some of its rows alone, by its own limit, offset, `FETCH` or `TOP`.
    pub fn limited(query: &Expression) -> bool {
        let (limit, offset) = match query {
            Expression::Select(select) if select.fetch.is_some() || select.top.is_some() => return true,
            Expression::Select(select) => (select.limit.is_some(), select.offset.is_some()),
            Expression::Union(set) => (set.limit.is_some(), set.offset.is_some()),
            Expression::Intersect(set) => (set.limit.is_some(), set.offset.is_some()),
            Expression::Except(set) => (set.limit.is_some(), set.offset.is_some()),
            _ => return false,
        };
        limit || offset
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

    /// The paths of the scopes among `all`, a query's, whose `ORDER BY` decides which rows they
    /// keep: the outermost, where it is `limited`, and each `SELECT` with a `DISTINCT ON`, which
    /// keeps the first row of each value of its keys.
    pub fn by_order(all: &[Scoped], limited: bool) -> Vec<ScopePath> {
        let chosen =
            |scope: &Scope| matches!(query_of(scope), Expression::Select(select) if select.distinct_on.is_some());
        let outermost = ScopePath::default();
        let kept = all.iter().filter(|scoped| chosen(scoped.scope) || (limited && scoped.path == outermost));
        kept.map(|scoped| scoped.path.clone()).collect()
    }

    /// This reach with the indices of the output columns, whose projections `order` gives,
    /// and the engine's lineage of each against `schema`, as [`workaround::lineages`] reads
    /// it from the text that the engine reads for `sql`, the piece's; none where the engine
    /// gives none; where [`Reach::gated`] says so, and for no other. Where its steps are read, and
    /// it has one: the scopes of the query that the engine reads, `query`, the piece's, where that
    /// text is `sql`, prepared once, as [`Reach::prepared`] does.
    pub fn with_outputs(
        mut self,
        sql: &str,
        query: &Expression,
        order: &[usize],
        schema: &ValidationSchema,
        dialect: &dyn Grammar,
    ) -> Reach {
        self.order = order.to_vec();
        let (gated, paths) = (self.gated(), self.steps.iter().flatten().next().is_some());
        if !gated && !paths {
            return self;
        }
        let (text, polyglot) = (dialect.polyglot_text(sql), dialect.polyglot());
        let schema = mapping_schema_from_validation_schema_with_dialect(schema, polyglot);
        let read = (gated || text != sql).then(|| Write::query(&text, dialect).ok()).flatten();
        let prepared = if text == sql { Some(query) } else { read.as_ref() };
        self.scoped = prepared.filter(|_| paths).and_then(|query| Reach::prepared(query, &schema, dialect));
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

    /// The scopes of `query` prepared against `schema` as the engine prepares a query for its
    /// lineage, its branches in parentheses read without them, which the engine would wrap in a
    /// derived table of its own; none where the preparation fails.
    pub fn prepared(query: &Expression, schema: &MappingSchema, dialect: &dyn Grammar) -> Option<Scope> {
        let polyglot = dialect.polyglot();
        // Unaliased tables kept, unaliased subqueries aliased, set operations kept.
        let tables = QualifyTablesOptions::new().with_alias_unaliased_tables(false);
        let tables = tables.with_normalize_set_operation_subqueries(false).with_dialect(polyglot);
        let columns = QualifyColumnsOptions::new().with_allow_partial(true).with_dialect(polyglot);
        let query = transform_all(query.clone(), &Reach::unwrapped).ok()?;
        let query = tracing::trace_span!("qualify_tables").in_scope(|| qualify_tables(query, &tables));
        let mut query =
            tracing::trace_span!("qualify_columns").in_scope(|| qualify_columns(query, schema, &columns)).ok()?;
        tracing::trace_span!("expand_cte_stars").in_scope(|| expand_cte_stars(&mut query, Some(schema)));
        Some(dialect.scope(&query))
    }

    /// `node`, where it is a set operation, with each of its branches that stands in parentheses
    /// without them.
    pub fn unwrapped(mut node: Expression) -> polyglot_sql::Result<Expression> {
        let branches = match &mut node {
            Expression::Union(set) => [&mut set.left, &mut set.right],
            Expression::Intersect(set) => [&mut set.left, &mut set.right],
            Expression::Except(set) => [&mut set.left, &mut set.right],
            _ => return Ok(node),
        };
        for branch in branches {
            if let Expression::Subquery(subquery) = branch
                && subquery.alias.is_none()
            {
                *branch = std::mem::replace(&mut subquery.this, Expression::Null(Null));
            }
        }
        Ok(node)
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
    /// rows only where they are kept by their order. A clause that decides rows reaches
    /// every output column where [`Reach::reads_all`] says so, and a use in a subquery reaches what
    /// the subquery's holder does, as [`Reach::subquery_rows`] finds it.
    pub fn rows(&self, path: &ScopePath, context: ColumnUseContext) -> Option<Vec<usize>> {
        match context {
            // The engine counts these in the upstream of the projection that holds them.
            ColumnUseContext::WindowPartition
            | ColumnUseContext::WindowOrder
            | ColumnUseContext::WindowFrame
            | ColumnUseContext::AggregateOrder => Some(Vec::new()),
            ColumnUseContext::Order if !self.ordered.contains(path) => (!self.limited).then(Vec::new),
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

    /// The clause of `location`, the write's location part, that holds the use `used`, in the
    /// piece at `piece` among its statement's: the first `INTERSECT`, `EXCEPT` or `MINUS` whose
    /// text holds the scope's first clause, as [`Reach::opening`] finds it; in a subquery, the
    /// clause whose text holds the outermost subquery's first clause, the innermost; else the
    /// clause of the scope that [`Location::by_head`] finds.
    pub fn clause(&self, used: &ClauseUse, location: &Location, piece: usize) -> Option<usize> {
        let (scope, clauses) = (self.opening(&used.path, location)?, &location.clauses);
        let filtering =
            |clause: &Clause| SETS[1..4].contains(&clause.keyword.as_str()) && clause.holds(scope.place.offset);
        let held = match used.path.subquery() {
            Some(subquery) => self
                .opening(&subquery, location)
                .and_then(|outer| clauses.iter().rposition(|clause| clause.holds(outer.place.offset))),
            None => location.by_head(scope, used.expression, piece),
        };
        clauses.iter().position(filtering).or(held)
    }

    /// The first clause of the scope at `path` in `location`: of a step,
    /// the first at or after its place; of the outermost query, as [`Location::outermost`] finds
    /// it; none for a step without a place.
    pub fn opening<'c>(&self, path: &ScopePath, location: &'c Location) -> Option<&'c Clause> {
        match self.steps.iter().flatten().find(|step| step.scope == *path) {
            Some(step) => step.place.and_then(|at| location.clauses.iter().find(|clause| clause.place >= at)),
            None => location.outermost(),
        }
    }

    /// The column, reported as `column`, of the one known relation that the query reads and that
    /// the engine reports as `source`: none for a relation unknown to the catalog, whose
    /// gap says it; the engine's text when it names no such column, or several.
    pub fn end(&self, source: &str, column: &str, catalog: &dyn Known) -> Result<Option<End>, String> {
        let unresolved = || format!("{source}.{column}");
        let mut read = self.relations.iter().filter(|relation| relation.reported_as(source));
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

/// The tables of one part that `query` names at any level, as a CTE is named.
fn tables_of_one_part(query: &Expression) -> Vec<&TableRef> {
    let tables = query.dfs().filter_map(|node| match node {
        Expression::Table(table) => Some(&**table),
        _ => None,
    });
    tables.filter(|table| of_one_part(table)).collect()
}
