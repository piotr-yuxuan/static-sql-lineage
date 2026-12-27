// SPDX-License-Identifier: EUPL-1.2
//! The tree of a query read into the queries that it holds: what each reads, which of them are
//! steps, and the names of its output columns.

use std::cell::LazyCell;
use std::collections::HashSet;
use std::ops::Range;

use polyglot_sql::expressions::{
    Cte, Expression, Identifier, Join, JoinKind, JoinedTable, LateralView, Literal, Sample,
};
use polyglot_sql::expressions::{Select, Star, TableRef, Values, With};
use polyglot_sql::traversal::ExpressionWalk;

use crate::engine::query::{
    Body, Condition, From, Heading, Operation, Origins, Output, Paired, Queried, Queries, Seen, Shown, Source, Stand,
    Unmatched, Value,
};
use crate::engine::sql::{Chosen, Sql};
use crate::engine::steps::{ClauseHead, StepKind, StepPath};
use crate::engine::words::Words;
use crate::engine::workaround;
use crate::shared::name::{Name, RelationName};
use crate::write::{Place, Step};

/// The reading of a tree into its queries: the text that the tree is parsed from; the queries found
/// so far; the CTEs in scope where it stands, each its name and its query, the nearest last; and what
/// waits for the next query, as the first branch of a set operation.
pub struct Nesting<'r, 't> {
    pub sql: &'r Sql<'t>,
    pub found: Queries<'t>,
    ctes: Vec<(Name, usize)>,
    first: First<'t>,
}

/// What waits for the first branch of a set operation that is none itself: the set operations that it
/// is the first branch of, whose columns it names, each with the list after the name of its step; and the
/// CTE that they are, if it may read itself, by its name and its query, in the branches after that one.
#[derive(Clone, Default)]
struct First<'t> {
    sets: Vec<(usize, &'t [Identifier])>,
    recursive: Option<(Name, usize)>,
}

/// What a query is to the one around it: a step of a kind, or a branch, none for what its `FROM` holds
/// that is no step; its name, with its offset, and the list after it; the clause of the query around it
/// that holds it; and where it stands, if it may read the names of that query.
#[derive(Clone, Default)]
pub struct Held<'t> {
    kind: Option<StepKind>,
    parent: Option<usize>,
    name: Option<&'t Identifier>,
    list: &'t [Identifier],
    clause: ClauseHead,
    within: Option<Stand>,
}

/// A `FROM` as it is read; and where what stands since the last comma, or in its parentheses, begins,
/// among the sources and among what they show.
#[derive(Default)]
pub struct Joining<'t> {
    pub from: From<'t>,
    since: (usize, usize),
    /// Whether the source that is read may read the names of those before it, as under `APPLY`.
    lateral: bool,
}

/// The alias of a function that gives rows: its name, if any; the names of its first columns; and its offset
/// where the parser keeps it.
#[derive(Default)]
pub struct Alias {
    parts: Vec<Name>,
    listed: Vec<Option<Name>>,
    at: Option<usize>,
}

impl<'r, 't> Nesting<'r, 't> {
    /// The queries that `tree`, a query parsed from `sql`, holds, itself the first.
    pub fn queries(tree: &'t Expression, sql: &'r Sql<'t>) -> Queries<'t> {
        let (found, ctes, first) = Default::default();
        let mut nesting = Nesting { sql, found, ctes, first };
        nesting.found.prefers_merged = sql.dialect.prefers_merged_keys();
        nesting.query(tree, Held::default());
        nesting.found
    }

    /// Reads `node`, a query, as what `held` says that it is, and gives its index. The CTEs of its own
    /// `WITH` are in scope in it alone.
    fn query(&mut self, node: &'t Expression, held: Held<'t>) -> usize {
        let nodes: Vec<&Expression> = Queries::parenthesized(node).collect();
        let around = |node: &&'t Expression| if let Expression::Subquery(held) = node { Some(&**held) } else { None };
        let core = nodes[nodes.len() - 1];
        let index = self.hold(core, &held);
        self.found.all[index].around = nodes.iter().filter_map(around).collect();
        nodes.iter().for_each(|node| self.found.stands(node, index));
        let scope = self.ctes.len();
        if self.recursive(&held) {
            self.first.recursive = self.found.all[index].name.clone().map(|name| (name, index));
        }
        if let Some(operation) = Operation::of(core) {
            self.set(index, operation, held.list);
        } else {
            let first = std::mem::take(&mut self.first);
            self.read(index, core, held.list);
            for (set, list) in first.sets {
                self.found.all[set].columns = self.branches(index, None, (false, list));
                self.found.all[set].unsaid = self.found.all[index].unsaid.clone();
            }
        }
        self.inner(index, nodes);
        self.ctes.truncate(scope);
        index
    }

    /// Adds `core`, a query that `held` says what it is, before it is read, and gives its index. A set
    /// operation that is a branch of another is no step.
    pub fn hold(&mut self, core: &'t Expression, held: &Held<'t>) -> usize {
        let index = self.found.all.len();
        let paired = held.kind == Some(StepKind::Branch) && Operation::of(core).is_some();
        let above = held.parent.map(|parent| &self.found.all[parent]);
        let path = match (above, held.kind) {
            (Some(above), Some(kind)) => above.path.child(kind, index),
            (Some(above), None) => above.path.clone(),
            (None, _) => StepPath::default(),
        };
        let within = held.within.clone().or_else(|| above?.within.clone());
        self.found.all.push(Queried {
            kind: if paired { None } else { held.kind },
            name: held.name.and_then(|name| workaround::unplaced_name(name, self.sql)),
            path,
            clause: held.clause,
            within,
            node: core,
            around: Vec::new(),
            named: held.name,
            body: Body::Unread,
            from: From::default(),
            columns: Heading::default(),
            unsaid: Heading::whole(Vec::new()),
            taken: held.list.len(),
            collected: false,
        });
        index
    }

    /// Reads `core`, the query at `index`, no set operation, whose first columns `list` names.
    fn read(&mut self, index: usize, core: &'t Expression, list: &'t [Identifier]) {
        let columns = match core {
            Expression::Select(select) => self.select(index, select),
            Expression::Values(values) => self.values(index, values),
            Expression::JoinedTable(_) | Expression::Table(_) => self.whole(index, core),
            Expression::Pivot(_) | Expression::Unpivot(_) => {
                return self.pivoted(index, core, Joining::default(), list);
            }
            _ => return self.unread(index, core),
        };
        self.found.all[index].columns = self.relisted(columns, list, Output::renamed);
    }

    /// Tells that nothing reads `core`, the query at `index`, a form unknown here, and keeps the relations that
    /// it names, which it reads all the same.
    pub fn unread(&mut self, index: usize, core: &'t Expression) {
        self.found.unknown.push(core.variant_name());
        self.found.unnamed = true;
        let mut joining = Joining::default();
        let within = core.dfs().filter(|node| !std::ptr::eq(*node, core));
        let tables = within.filter(|node| matches!(node, Expression::Table(_)));
        tables.for_each(|table| self.source(index, table, "FROM".into(), &mut joining));
        self.found.all[index].from = joining.from;
    }

    /// Reads `select`, the query at `index`, and gives its output columns.
    pub fn select(&mut self, index: usize, select: &'t Select) -> Heading<Output<'t>> {
        self.with(index, select.with.as_ref());
        self.found.all[index].body = Body::Select(select);
        let mut joining = Joining::default();
        for node in select.from.iter().flat_map(|from| &from.expressions) {
            joining.since = (self.found.sources.len(), joining.from.shown.len());
            self.source(index, node, "FROM".into(), &mut joining);
        }
        self.joins(index, (&select.joins, &select.lateral_views), None, &mut joining);
        let (columns, unsaid) = self.listed(&select.expressions, &joining.from);
        self.found.all[index].unsaid = unsaid;
        self.found.all[index].from = joining.from;
        columns
    }

    /// Reads `values`, the query at `index`, and gives its columns, as the dialect names them.
    pub fn values(&mut self, index: usize, values: &'t Values) -> Heading<Output<'t>> {
        self.found.all[index].body = Body::Plain;
        let rows: Vec<_> = values.expressions.iter().map(|row| &row.expressions).collect();
        let count = rows.iter().map(|row| row.len()).max().unwrap_or(0);
        let column = |at: usize| {
            let given = rows.iter().filter_map(|row| row.get(at)).collect();
            Output::of(self.sql.dialect.name_of_value(at), Value::Each(given))
        };
        Heading::whole((0..count).map(column).collect())
    }

    /// Reads `core`, the query at `index`, a table or a join in parentheses, and gives its columns: all that
    /// it shows.
    pub fn whole(&mut self, index: usize, core: &'t Expression) -> Heading<Output<'t>> {
        self.found.all[index].body = Body::Plain;
        let mut joining = Joining::default();
        match core {
            Expression::JoinedTable(joined) => self.joined(index, joined, "FROM".into(), &mut joining),
            _ => self.source(index, core, "FROM".into(), &mut joining),
        }
        let Heading { known, placed, all } = joining.from.starred(&self.found);
        let mut known: Vec<Output> = known.iter().map(Shown::listed).collect();
        self.doubt(&mut known, &joining.from.sources, &Heading::whole(Vec::new()));
        self.found.all[index].unsaid = self.unsaid(&joining.from.sources, usize::MAX);
        self.found.all[index].from = joining.from;
        Heading { known, placed, all }
    }

    /// Whether the query that `held` says what it is, a CTE, may read itself by its name.
    fn recursive(&self, held: &Held) -> bool {
        let with = held.parent.filter(|_| held.kind == Some(StepKind::Cte));
        let with = with.and_then(|parent| Queries::with(self.found.all[parent].node));
        with.is_some_and(|with| with.recursive || self.sql.dialect.recursive_unmarked())
    }

    /// Adds to `ordered` the CTE at `at` of `ctes`, after those that it reads, unless it is `seen` already, which
    /// the CTEs that read each other are.
    pub fn ctes(&self, ctes: &'t [Cte], at: usize, seen: &mut Vec<usize>, ordered: &mut Vec<&'t Cte>) {
        if seen.contains(&at) {
            return;
        }
        seen.push(at);
        for node in ctes[at].this.dfs() {
            let Expression::Table(table) = node else { continue };
            let name = self.sql.name_alone(table);
            let read = ctes.iter().position(|other| name.is_some() && self.sql.name(&other.alias) == name);
            read.into_iter().for_each(|read| self.ctes(ctes, read, seen, ordered));
        }
        ordered.push(&ctes[at]);
    }

    /// Reads the CTEs of `with`, that of the query at `index`, each in the scope of those before it, in the order
    /// of the text or, where the dialect lets one read a later one, as [`Nesting::ctes`] orders them.
    pub fn with(&mut self, index: usize, with: Option<&'t With>) {
        let mut ctes: Vec<&Cte> = with.iter().flat_map(|with| &with.ctes).collect();
        if let Some(With { ctes: listed, recursive: true, .. }) = with
            && self.sql.dialect.reads_later_ctes()
        {
            let mut seen = Vec::new();
            ctes.clear();
            (0..listed.len()).for_each(|at| self.ctes(listed, at, &mut seen, &mut ctes));
        }
        for cte in ctes {
            let (kind, parent, name) = (Some(StepKind::Cte), Some(index), Some(&cte.alias));
            let step = self.query(&cte.this, Held { kind, parent, name, list: &cte.columns, ..Held::default() });
            if !cte.key_expressions.is_empty() {
                self.found.unknown.push("the USING KEY of a CTE");
            }
            if with.is_some_and(|with| with.search.is_some()) {
                // The columns that a `SEARCH` or a `CYCLE` adds to one of them.
                self.found.all[step].columns.all = Err(None);
            }
            self.ctes.extend(self.found.all[step].name.clone().map(|name| (name, step)));
        }
    }

    /// Reads the query at `index`, which `operation` is, and whose first columns `list` names.
    pub fn set(&mut self, index: usize, operation: Operation<'t>, list: &'t [Identifier]) {
        let mut first = std::mem::take(&mut self.first);
        self.with(index, operation.with);
        if operation.otherwise {
            self.found.unknown.push("a set operation that pairs its columns by a list");
        }
        if workaround::overreaching(&operation) {
            self.found.unknown.push("a set operation after a branch that begins with FROM");
        }
        first.sets.push((index, list));
        let recursive = first.recursive.clone();
        let held = Held { kind: Some(StepKind::Branch), parent: Some(index), ..Held::default() };
        self.first = first;
        let left = self.query(operation.branches[0], held.clone());
        self.first = First::default();
        self.ctes.extend(recursive);
        let branches = [left, self.query(operation.branches[1], held)];
        self.found.all[index].columns = self.branches(branches[0], Some(branches[1]), (operation.by_name, list));
        let compared = self.found.at(workaround::compared(&operation)).unwrap_or(left);
        let compares = operation.compares.map(|word| (word, [compared, branches[1]]));
        let Operation { filters, by_name, .. } = operation;
        let naming = branches.iter().take(if by_name { 2 } else { 1 }).map(|at| self.found.all[*at].unsaid.clone());
        self.found.all[index].unsaid = naming.fold(Heading::whole(Vec::new()), Heading::then);
        self.found.all[index].body = Body::Set { compares, filters, by_name, branches };
    }

    /// The output columns of a set operation of the queries at `first` and at `second`, none while it is
    /// not read, the columns paired by name or by place, as far as this is known; the first branch names them,
    /// but for the first ones, which `list` names. Where others of the first branch are unknown, those of the second
    /// that no known one pairs with have no name.
    fn branches(
        &self,
        first: usize,
        second: Option<usize>,
        (by_name, list): (bool, &[Identifier]),
    ) -> Heading<Output<'t>> {
        let query = |index: usize| &self.found.all[index];
        let (first, second) = (query(first), second.map(query));
        let left = first.names_beside(second, by_name);
        let mut right = second.map_or(Heading::whole(Vec::new()), |second| second.names_beside(Some(first), by_name));
        if !by_name && left.all.is_ok() {
            right.known.truncate(left.known.len());
        }
        let known = Output::paired(&left.known, &right.known, by_name);
        let all = left.all.and(if by_name { right.all } else { Ok(()) });
        let placed = if by_name && all.is_err() { 0 } else { known.len() };
        self.relisted(Heading { known, placed, all }, list, Output::renamed)
    }

    /// Reads the queries that the expressions of the one at `index` hold, `nodes` being its node and the
    /// parentheses around it: first those of the conditions of its joins, then of the items of its select list,
    /// each of which reads the aliases before it, where the dialect lets it.
    pub fn inner(&mut self, index: usize, nodes: Vec<&'t Expression>) {
        let reads = self.sql.dialect.reads_aliases();
        let joins = self.found.all[index].from.joins.iter().map(|joined| (joined.stand(index, reads), joined.join));
        let joins: Vec<(Stand, &Join)> = joins.collect();
        joins.into_iter().for_each(|(stand, join)| self.subqueries(&stand, join.on.iter().collect()));
        let stand = Stand::of(index, reads);
        for node in nodes {
            if let Expression::Select(select) = node {
                let items = select.expressions.iter().enumerate();
                items.for_each(|(at, item)| self.subqueries(&stand.in_item(at), vec![item]));
            }
            if let Expression::TableSample(sampled) = node {
                self.sampled(sampled.sample.as_deref());
            }
            self.subqueries(&stand, node.children());
        }
    }

    /// Reads the queries that `nodes`, which stand at `stand`, are or hold, but those that are read, as a step of
    /// a `WITH` or of a `FROM`.
    pub fn subqueries(&mut self, stand: &Stand, nodes: Vec<&'t Expression>) {
        for node in nodes {
            if self.found.at(node).is_some() {
                continue;
            }
            if Queries::is(node) {
                let (kind, parent, within) = (Some(StepKind::Subquery), Some(stand.query), Some(stand.clone()));
                self.query(node, Held { kind, parent, within, ..Held::default() });
                continue;
            }
            self.subqueries(stand, node.children());
            if let Expression::Function(call) = node
                && call.name.eq_ignore_ascii_case("array")
            {
                let queries = call.args.iter().flat_map(Queries::parenthesized);
                let collected: Vec<usize> = queries.filter_map(|query| self.found.at(query)).collect();
                collected.into_iter().for_each(|query| self.found.all[query].collected = true);
            }
        }
    }

    /// Reads `joins` and the lateral views after them, of the query at `index`, into `joining`; each join is
    /// the clause `clause` or, without one, that of its place.
    fn joins(
        &mut self,
        index: usize,
        (joins, views): (&'t [Join], &'t [LateralView]),
        clause: Option<ClauseHead>,
        joining: &mut Joining<'t>,
    ) {
        for (at, join) in joins.iter().enumerate() {
            self.join(index, join, clause.unwrap_or(ClauseHead { words: "JOIN", at: Some(at), holds: false }), joining);
        }
        for view in views {
            let named = view.column_aliases.iter().map(|name| self.sql.name(name)).collect();
            let parts = view.table_alias.iter().filter_map(|name| self.sql.name(name)).collect();
            let clause = clause.unwrap_or("LATERAL VIEW".into());
            let mut source = self.function(index, &view.this, Alias { parts, listed: named, at: None }, clause);
            if !view.column_aliases.is_empty() {
                // The list of a lateral view names all its columns.
                source.columns.known.pop();
                source.columns = Heading::whole(source.columns.known);
            }
            self.add(source, joining);
        }
    }

    /// Reads `join`, of the query at `index` and the clause `clause`, into `joining`: its source, its keys,
    /// and the pivots of all that stands since the last comma.
    fn join(&mut self, index: usize, join: &'t Join, clause: ClauseHead, joining: &mut Joining<'t>) {
        let (count, right) = (joining.from.sources.len(), joining.from.shown.len());
        if join.kind == JoinKind::Implicit {
            joining.since = (self.found.sources.len(), right);
        }
        let (natural, kept, hides) = Unmatched::of(join.kind).unwrap_or_else(|| {
            self.found.unknown.push("join");
            (false, Unmatched::Both, false)
        });
        if join.deferred_condition && !join.using.is_empty() {
            self.found.unknown.push("a USING after another join");
        }
        use JoinKind as Kind;
        let around = joining.lateral;
        joining.lateral |= matches!(join.kind, Kind::CrossApply | Kind::OuterApply | Kind::Lateral | Kind::LeftLateral);
        let (joined, pivots) = workaround::joined_and_pivots(join, self.sql.dialect.pivots_joins());
        self.source(index, joined, clause, joining);
        joining.lateral = around;
        let names = if natural {
            joining.common(right, &self.found)
        } else {
            join.using.iter().map(|key| self.sql.name(key)).collect()
        };
        let first = self.sql.dialect.keys_first();
        let keys = joining.keys(names, (count, right), (kept, hides), first, &self.found);
        joining.from.sources[count..].iter().for_each(|at| self.found.sources[*at].hidden |= hides);
        let sees = joining.since.0..self.found.sources.len();
        joining.from.joins.push(Condition { join, clause, sees, keys });
        for pivot in pivots {
            let since = joining.since;
            let taken = joining.taken();
            let held = Held { parent: Some(index), clause, ..Held::default() };
            let step = self.hold(pivot, &held);
            self.found.stands(pivot, step);
            self.moved(index, step, &taken);
            if self.sql.dialect.pivots_joins() {
                self.pivoted(step, pivot, taken, &[]);
            } else {
                self.found.unknown.push("a pivot after a join");
                self.found.all[step].from = taken.from;
                self.inner(step, vec![pivot]);
            }
            joining.since = since;
            self.add(self.pivot_source(step, pivot), joining);
        }
    }

    /// Lets the laterals of `taken`, the `FROM` that the query at `to` reads in the place of that at `index`, read
    /// the names of the former.
    pub fn moved(&mut self, index: usize, to: usize, taken: &Joining<'t>) {
        for source in &taken.from.sources {
            let Origins::Query(step) = self.found.sources[*source].what else { continue };
            let within = self.found.all[step].within.iter_mut();
            within.filter(|stand| stand.query == index).for_each(|stand| stand.query = to);
        }
    }

    /// Reads `joined`, a join in parentheses in the clause `clause` of the query at `index`, into `joining`.
    fn joined(&mut self, index: usize, joined: &'t JoinedTable, clause: ClauseHead, joining: &mut Joining<'t>) {
        let since = joining.since;
        joining.since = (self.found.sources.len(), joining.from.shown.len());
        self.source(index, &joined.left, clause, joining);
        let clause = Some(ClauseHead { holds: true, ..clause });
        self.joins(index, (&joined.joins, &joined.lateral_views), clause, joining);
        joining.since = since;
    }

    /// Reads `node`, a source in the clause `clause` of the query at `index`, into `joining`.
    pub fn source(&mut self, index: usize, node: &'t Expression, clause: ClauseHead, joining: &mut Joining<'t>) {
        let source = match node {
            Expression::Table(table) => {
                self.table(index, (node, table), (table.alias.as_ref(), &table.column_aliases), clause, joining)
            }
            // The target or the source of a `MERGE`, whose alias the parser keeps apart.
            Expression::Alias(alias) if let Expression::Table(table) = &alias.this => {
                let named = (Some(&alias.alias), &alias.column_aliases[..]);
                self.table(index, (&alias.this, table), named, clause, joining)
            }
            Expression::Paren(paren) => return self.source(index, &paren.this, clause, joining),
            Expression::TableSample(sampled) if let Some(held) = &sampled.this => {
                self.sampled(sampled.sample.as_deref());
                return self.source(index, held, clause, joining);
            }
            Expression::JoinedTable(joined) if joined.alias.is_none() => {
                return self.joined(index, joined, clause, joining);
            }
            _ => self.held(index, node, clause, joining.lateral),
        };
        self.add(source, joining);
    }

    /// Tells the column by which `sample`, that of a source, chooses its rows, if it does: nothing reads it.
    fn sampled(&mut self, sample: Option<&Sample>) {
        if sample.is_some_and(|sample| sample.bucket_field.is_some()) {
            self.found.unknown.push("a sample by the buckets of a column");
        }
    }

    /// The source that `node` is, in the clause `clause` of the query at `index`, which is no name of a
    /// relation: a query, or what is read as one; else a function that gives rows.
    pub fn held(&mut self, index: usize, node: &'t Expression, clause: ClauseHead, lateral: bool) -> Source {
        let lateral = lateral || self.sql.dialect.lateral_unmarked();
        if let Some((value, names)) = workaround::walked(node, self.sql.dialect) {
            let mut names = names.into_iter().map(|name| self.sql.dialect.name_said(name));
            let parts = names.next().flatten().into_iter().collect();
            let alias = Alias { parts, listed: names.collect(), at: None };
            return self.function(index, value, alias, clause);
        }
        let held = Held { parent: Some(index), clause, ..Held::default() };
        if let Some(input) = Queries::pivoted(node) {
            // What it reads may read the names of the sources before it.
            let lateral = lateral || matches!(input, Expression::Subquery(read) if read.lateral);
            let step = self.query(node, Held { within: lateral.then(|| self.before(index)), ..held });
            return self.pivot_source(step, node);
        }
        let Some((node, held)) = self.derived(node, held, lateral) else { return self.called(index, node, clause) };
        let step = self.query(node, held);
        let query = &self.found.all[step];
        let (parts, columns) = (query.name.iter().cloned().collect(), query.names());
        Source { parts, what: Origins::Query(step), columns, taken: 0, hidden: false }
    }

    /// Where a source of the query at `query` stands that may read the names of those before it.
    pub fn before(&self, query: usize) -> Stand {
        Stand { query, sees: Some(0..self.found.sources.len()), ..Stand::default() }
    }

    /// The query that `node`, in a `FROM`, holds, with `held` completed by its alias and the list after it;
    /// none where it holds no query. A derived table may read the names of the sources before it where it says
    /// so, or where it is `lateral`, by its join or by the dialect.
    pub fn derived(&self, node: &'t Expression, held: Held<'t>, lateral: bool) -> Option<(&'t Expression, Held<'t>)> {
        Some(match node {
            Expression::Subquery(derived) => {
                let within = held.parent.filter(|_| lateral || derived.lateral).map(|query| self.before(query));
                let (kind, name) = (Some(StepKind::DerivedTable), derived.alias.as_ref());
                (node, Held { kind, name, list: &derived.column_aliases, within, ..held })
            }
            Expression::Alias(alias) if matches!(alias.this, Expression::Paren(_) | Expression::TableSample(_)) => {
                (&alias.this, Held { name: Some(&alias.alias), list: &alias.column_aliases, ..held })
            }
            Expression::JoinedTable(joined) => (node, Held { name: joined.alias.as_ref(), ..held }),
            Expression::Values(values) => {
                (node, Held { name: values.alias.as_ref(), list: &values.column_aliases, ..held })
            }
            _ => return None,
        })
    }

    /// Adds `source` to `joining`, which shows its columns after the others.
    pub fn add(&mut self, mut source: Source, joining: &mut Joining<'t>) {
        let at = self.found.sources.len();
        self.numbered(&mut source.columns);
        joining.from.shown.extend(source.shown(at));
        joining.from.sources.push(at);
        self.found.sources.push(source);
    }

    /// Names each of `columns`, those of a source, that is one of those before it, where the dialect tells them apart by a
    /// number: the first that no other has, `k`, then `k_1`. Where one of them has a name that nobody can tell, nor can
    /// anybody tell this number, nor whether a name after it is this one.
    pub fn numbered(&self, columns: &mut Heading<Option<Name>>) {
        let (mut taken, mut untold, told) = (HashSet::new(), HashSet::new(), !columns.lacks_names());
        for column in columns.known.iter_mut().filter(|_| self.sql.dialect.numbers_names()) {
            let Some(name) = column.take() else { continue };
            let (text, quoted) = (name.unquoted().map(str::to_string), name.unquoted().is_some());
            let text = text.unwrap_or_else(|| name.to_string());
            let numbers = (1..).map(|number| self.sql.dialect.name_kept(&format!("{text}_{number}"), quoted));
            let mut others = std::iter::once(Some(name.clone())).chain(numbers).flatten();
            let given = others.find(|other| !taken.contains(other)).expect("a number that no name has");
            if told || given == name && !self.numbered_from(&name).flatten().any(|name| untold.contains(&name)) {
                taken.insert(given.clone());
                *column = Some(given);
            } else {
                untold.insert(name);
            }
        }
    }

    /// `name`, and each name that a number would make it of where the dialect tells two alike apart by one, as
    /// [`Nesting::numbered`] does: `k_1_1`, `k_1`, then `k`.
    pub fn numbered_from(&self, name: &Name) -> impl Iterator<Item = Option<Name>> {
        let (text, quoted) = (name.unquoted().map(str::to_string), name.unquoted().is_some());
        let shorter = |text: &String| {
            let (name, number) = text.rsplit_once('_')?;
            number.parse::<usize>().ok().map(|_| name.to_string())
        };
        let texts = std::iter::successors(Some(text.unwrap_or_else(|| name.to_string())), shorter).skip(1);
        let numbered = texts.filter(|_| self.sql.dialect.numbers_names());
        std::iter::once(Some(name.clone())).chain(numbered.map(move |text| self.sql.dialect.name_kept(&text, quoted)))
    }

    /// The source that `node`, the table `table` in the clause `clause` of the query at `index`, is, by its
    /// alias and the list after it: in Redshift, a walk into a value of a source before it in `joining`,
    /// which its first part names; the relation that Snowflake's `IDENTIFIER` names; else what its name names.
    fn table(
        &mut self,
        index: usize,
        (node, table): (&'t Expression, &'t TableRef),
        (alias, list): (Option<&Identifier>, &[Identifier]),
        clause: ClauseHead,
        joining: &Joining<'t>,
    ) -> Source {
        self.sampled(table.table_sample.as_deref());
        let first = table.catalog.as_ref().or(table.schema.as_ref()).and_then(|part| self.sql.name(part));
        let alias = alias.map(|alias| workaround::unplaced_name(alias, self.sql).into_iter().collect::<Vec<_>>());
        let is = |at: &usize| first.is_some() && self.found.sources[*at].parts.last() == first.as_ref();
        if self.sql.dialect.navigates() && joining.from.sources.iter().any(is) {
            return self.function(index, node, Alias { parts: alias.unwrap_or_default(), ..Alias::default() }, clause);
        }
        let source = match &table.identifier_func {
            Some(function) => self.identified(function),
            None => self.relation(table),
        };
        let Some(mut source) = source else {
            self.found.unknown.push("table");
            self.found.unnamed = true;
            return self.function(index, node, Default::default(), clause);
        };
        source.parts = alias.unwrap_or(source.parts);
        // The names that a CTE gives are told apart before the list names some of them.
        self.numbered(&mut source.columns);
        source.columns = self.relisted(source.columns, list, |column, name| *column = name);
        source.taken = list.len();
        source
    }

    /// The source that the name `table` names: the CTE in scope of that name, where it is of one part, or a
    /// relation; none where the parser made it.
    pub fn relation(&self, table: &TableRef) -> Option<Source> {
        let named = self.sql.name_alone(table);
        let cte = self.ctes.iter().rev().find(|(name, _)| Some(name) == named.as_ref());
        if let Some((name, step)) = cte {
            let columns = self.found.all[*step].names();
            return Some(Source {
                parts: vec![name.clone()],
                what: Origins::Query(*step),
                columns,
                taken: 0,
                hidden: false,
            });
        }
        Some(self.known(self.sql.relation(table)?))
    }

    /// The source that `relation` is, as the catalog knows it.
    fn known(&self, relation: RelationName) -> Source {
        let parts = relation.parts().to_vec();
        let (relation, columns, all) = match self.sql.columns(&relation) {
            Some((known, columns)) => (known.clone(), columns.to_vec(), Ok(())),
            None => (relation.clone(), Vec::new(), Err(Some(relation))),
        };
        let known = columns.iter().cloned().map(Some).collect();
        Source {
            parts,
            what: Origins::Relation(relation, columns),
            columns: Heading::of(known, all),
            taken: 0,
            hidden: false,
        }
    }

    /// The relation that `call`, the `IDENTIFIER` or the `TABLE` of a string, names, if it is one.
    fn identified(&self, call: &Expression) -> Option<Source> {
        let Expression::Function(function) = call else { return None };
        let table = function.name.eq_ignore_ascii_case("table") && self.sql.dialect.names_by_text();
        let named = table || self.sql.identifies(&function.name);
        let [Expression::Literal(literal)] = &function.args[..] else { return None };
        let Literal::String(text) = &**literal else { return None };
        let relation = self.sql.dialect.relation_spelled(text, self.sql.defaults);
        Some(self.known(relation.ok().filter(|_| named)?))
    }

    /// The source that `node`, a call in the clause `clause` of the query at `index`, is: the relation that
    /// it names, or a function that gives rows, by its alias and the list after it.
    fn called(&mut self, index: usize, node: &'t Expression, clause: ClauseHead) -> Source {
        let node = if let Expression::AtIndex(at) = node { &at.this } else { node };
        let (call, named) = self.aliased(node);
        match self.identified(call) {
            Some(source) if named.parts.is_empty() => source,
            Some(source) => Source { parts: named.parts, ..source },
            None => self.function(index, call, named, clause),
        }
    }

    /// The call that `node` is without its alias; and this alias.
    pub fn aliased(&self, node: &'t Expression) -> (&'t Expression, Alias) {
        match node {
            Expression::Alias(alias) => {
                let listed = alias.column_aliases.iter().map(|name| self.sql.name(name)).collect();
                let parts = self.sql.name(&alias.alias).into_iter().collect();
                (&alias.this, Alias { parts, listed, at: alias.alias.span.map(|span| span.start) })
            }
            Expression::Lateral(lateral) => {
                let name = |text: &String, quoted| self.sql.dialect.name_kept(text, quoted);
                let alias = lateral.alias.iter().filter_map(|alias| name(alias, lateral.alias_quoted));
                let quoted = lateral.column_aliases_quoted.iter().chain(std::iter::repeat(&false));
                let listed = lateral.column_aliases.iter().zip(quoted);
                let listed = listed.map(|(text, quoted)| name(text, *quoted)).collect();
                (&lateral.this, Alias { parts: alias.collect(), listed, at: None })
            }
            _ => (node, Alias::default()),
        }
    }

    /// The source that `call`, a function that gives rows, or a walk into a value, in the clause `clause` of
    /// the query at `index`, is, by its alias, or its own name without one. It may read the names of the
    /// sources before it; and any column that nothing names is computed from what it reads, as the others are.
    pub fn function(
        &mut self,
        index: usize,
        call: &'t Expression,
        Alias { mut parts, listed, at }: Alias,
        clause: ClauseHead,
    ) -> Source {
        let within = Some(self.before(index));
        let held = Held { parent: Some(index), clause, within, ..Held::default() };
        let step = self.hold(call, &held);
        let (name, reads) = self.reads(step, call, at);
        if parts.is_empty() {
            let dialect = self.sql.dialect;
            let last = |name: &String| dialect.parts(name).map_or_else(|| name.clone(), |(_, last)| last);
            parts = name.iter().filter_map(|name| dialect.name_kept(&last(name), false)).collect();
        }
        let outputs = listed.into_iter().chain([None]);
        let known = outputs.map(|name| Output::of(name, Value::Computed(reads.clone()))).collect();
        self.found.all[step].body = Body::Function(name, reads);
        self.found.all[step].columns = Heading::of(known, Err(None));
        Source { parts, what: Origins::Query(step), columns: self.found.all[step].names(), taken: 0, hidden: false }
    }

    /// The name of the function that `call`, the query at `step`, calls, `at` the offset of its alias, and
    /// what it reads: its arguments; or, without a name, the value that a walk goes into.
    pub fn reads(
        &mut self,
        step: usize,
        call: &'t Expression,
        at: Option<usize>,
    ) -> (Option<String>, Vec<&'t Expression>) {
        let inner = match call {
            Expression::Function(function) if function.name.eq_ignore_ascii_case("table") => {
                function.args.first().unwrap_or(call)
            }
            Expression::TableArgument(argument) => &argument.this,
            _ => call,
        };
        if self.sql.dialect.navigates() && self.sql.parts(inner).is_some() {
            return (None, vec![inner]);
        }
        let name = self.sql.called(inner, at);
        if name.is_none() {
            self.unread(step, inner);
        }
        self.found.stands(call, step);
        self.inner(step, vec![call]);
        (name, inner.children())
    }

    /// The output columns that `items`, a select list over `from`, gives; and the names that those may have whose names
    /// nobody can tell.
    fn listed(&self, items: &'t [Expression], from: &From<'t>) -> (Heading<Output<'t>>, Heading<Option<Name>>) {
        let (mut listed, mut chosen) = (Heading::whole(Vec::new()), Heading::<Option<Name>>::whole(Vec::new()));
        for (at, item) in items.iter().enumerate() {
            // Without the comment that the parser keeps with it.
            let item = if let Expression::Annotated(annotated) = item { &annotated.this } else { item };
            let mut given = self.given(from, (at, item));
            let all = self.starring(item).is_some_and(|star| star.table.is_none());
            self.doubt(&mut given.known, if all { &from.sources } else { &[] }, &chosen);
            if !given.ordered() {
                chosen = chosen.then(self.chosen_names(from, item)).then(self.unsaid(&from.sources, usize::MAX));
            }
            listed = listed.then(given);
        }
        (listed, chosen)
    }

    /// Takes its name, outside the query, from each of `given` that a column before it may have too, so that nobody can
    /// tell which of them a name means: one of `chosen`, or one of those of `sources`, which a `*` lists, before its own,
    /// the first one for a key.
    pub fn doubt(&self, given: &mut [Output<'t>], sources: &[usize], chosen: &Heading<Option<Name>>) {
        for column in given {
            let own = if let Value::Listed(seen, _) = &column.value { seen.first() } else { None };
            let before = [chosen, &self.unsaid(sources, own.unwrap_or(0))];
            let untold = before.iter().any(|given| given.lacks_names());
            let held = |name| before.iter().any(|given| given.known.contains(&name));
            if untold || column.name.iter().flat_map(|name| self.numbered_from(name)).any(held) {
                column.renamed(None);
            }
        }
    }

    /// The names that the columns may have whose names nobody can tell, of those of `sources` before the one at `until`,
    /// where the dialect lets two columns share a name and tells them apart by a number: any, where a list names some of
    /// them; and else those of the others too, which a number may tell apart.
    pub fn unsaid(&self, sources: &[usize], until: usize) -> Heading<Option<Name>> {
        let before = sources.iter().filter(|at| **at < until && self.sql.dialect.numbers_names());
        let untold = before.map(|at| &self.found.sources[*at]).filter(|source| source.columns.lacks_names());
        let names = untold.filter(|source| !source.hidden).filter_map(|source| {
            let Origins::Query(query) = source.what else { return None };
            let query = &self.found.all[query];
            let others = source.columns.known.iter().filter(|name| name.is_some()).cloned().collect();
            // Of a relation whose columns are unknown, a gap says so already.
            let listed = source.taken.max(query.taken) > 0 && source.columns.all == Err(None);
            Some(if listed { Heading::default() } else { query.unsaid.clone().then(Heading::whole(others)) })
        });
        names.fold(Heading::whole(Vec::new()), Heading::then)
    }

    /// The `*` that `item`, of a select list, is, as DuckDB's `COLUMNS(*)` is too, if it is one.
    pub fn starring(&self, item: &'t Expression) -> Option<&'t Star> {
        match (item, self.sql.chosen(item)) {
            (Expression::Star(star), _) | (_, Some(Chosen::Star(star))) => Some(star),
            _ => None,
        }
    }

    /// The output columns that `item`, the one at `at` of a select list over `from`, gives: those of a `*`, as DuckDB's
    /// `COLUMNS(*)` is too, which names each by an alias; or the one that it is.
    pub fn given(&self, from: &From<'t>, (at, item): (usize, &'t Expression)) -> Heading<Output<'t>> {
        if let Some(star) = self.starring(item) {
            let mut listed = self.found.starred(from, (at, star), self.sql);
            if !matches!(item, Expression::Star(_)) {
                listed.known.iter_mut().for_each(|column| column.alias = Some(at));
            }
            return listed;
        }
        let placed = if self.sql.spreads(item) { 0 } else { 1 };
        let aliased = workaround::string_aliased(item, self.sql.dialect);
        let (name, item) = aliased.unwrap_or_else(|| (self.named(item, from), item));
        // An alias such as `"x_\0"` is a pattern of the names of several columns, and none of them.
        let name = name.filter(|name| placed > 0 || !name.to_string().contains('\\'));
        // The others that an alias names have a number after it.
        let all = if placed == 0 && name.is_some() { Err(None) } else { Ok(()) };
        Heading { known: vec![Output::of(name, Value::Item(at, item))], placed, all }
    }

    /// The names that the columns which `COLUMNS` chooses in `item`, of a select list over `from`, may have: its alias,
    /// if it has one, else theirs.
    pub fn chosen_names(&self, from: &From<'t>, item: &'t Expression) -> Heading<Option<Name>> {
        let named = self.named(item, from);
        if named.is_some() {
            return Heading::whole(vec![named]);
        }
        let names = self.sql.repeated(item).map(|chosen| match chosen {
            Chosen::Star(star) => self.found.starred(from, (0, star), self.sql).kept(|column| Some(column.name)),
            Chosen::Named(names) => Heading::whole(names.into_iter().map(|mut parts| parts.pop()).collect()),
            Chosen::Matched | Chosen::Untold => from.starred(&self.found).kept(|shown| Some(shown.name)),
        });
        names.fold(Heading::whole(Vec::new()), Heading::then)
    }

    /// The name that `item`, of a select list over `from`, gives its column: its alias, or the last part of the
    /// name, or of the path into a value, that it is, a word that a column has for its name among them; none for
    /// any other.
    fn named(&self, item: &Expression, from: &From) -> Option<Name> {
        match item {
            Expression::Alias(alias) => self.sql.name(&alias.alias),
            Expression::Column(_) | Expression::Dot(_) if self.sql.names(item) => self.sql.path(item)?.pop(),
            _ => self.sql.word(item).filter(|word| from.shown.iter().any(|shown| shown.name.as_ref() == Some(word))),
        }
    }

    /// `columns`, the first of them named as `list` says, by position, by `rename`; where it names any, those that
    /// stand at no known place have no name, and others may have theirs.
    pub fn relisted<T>(
        &self,
        mut columns: Heading<T>,
        list: &[Identifier],
        rename: impl Fn(&mut T, Option<Name>),
    ) -> Heading<T> {
        if !list.is_empty() && !columns.ordered() {
            columns.known.iter_mut().skip(columns.placed).for_each(|column| rename(column, None));
            columns.all = columns.all.and(Err(None));
        }
        let named = list.iter().map(|given| workaround::unplaced_name(given, self.sql));
        columns.known.iter_mut().take(columns.placed).zip(named).for_each(|(column, given)| rename(column, given));
        columns
    }
}

impl<'t> Joining<'t> {
    /// Takes what stands since the last comma, or in the parentheses, as the `FROM` of a query of its own.
    fn taken(&mut self) -> Joining<'t> {
        let (first, since) = (self.from.sources.iter().position(|at| *at >= self.since.0), self.since);
        let sources = first.map_or_else(Vec::new, |first| self.from.sources.split_off(first));
        let joins = std::mem::take(&mut self.from.joins).into_iter();
        let (taken, left) = joins.partition(|joined| joined.sees.start >= since.0);
        self.from.joins = left;
        let from = From { sources, joins: taken, shown: self.from.shown.split_off(since.1) };
        Joining { from, since: (since.0, 0), lateral: false }
    }

    /// The names that both sides of a `NATURAL` join show, the right one from the place `right` on, each once, in
    /// the order of the left one; then none, where a side may show another.
    pub fn common(&self, right: usize, found: &Queries) -> Vec<Option<Name>> {
        let mut since = self.from.sources.iter().filter(|at| **at >= self.since.0).map(|at| &found.sources[*at]);
        let unknown = since.any(|source| !source.hidden && source.columns.lacks_names()).then_some(None);
        let (left, other) = self.from.shown.split_at(right);
        let (left, other) = (found.names_of(&left[self.since.1..]), found.names_of(other));
        let left = left.iter().enumerate().filter(|(at, name)| other.contains(name) && !left[..*at].contains(name));
        left.map(|(_, name)| Some(name.clone())).chain(unknown).collect()
    }

    /// The keys `names` of a join, whose right side begins at `count` among the sources and at `right` among
    /// what they show, and which keeps the rows that `kept` says: each looked up on both sides, then shown
    /// as one, before the other columns since the last comma where the keys come `first`, else in the place
    /// of the left one; as it is on the left where the join `hides` its right side.
    pub fn keys(
        &mut self,
        names: Vec<Option<Name>>,
        (count, right): (usize, usize),
        (kept, hides): (Unmatched, bool),
        first: bool,
        found: &Queries,
    ) -> Vec<Paired> {
        let (mut keys, mut merged) = (Vec::new(), Vec::new());
        let since = self.from.sources.iter().position(|at| *at >= self.since.0).unwrap_or(count);
        for name in names {
            let Some(name) = name else {
                let missing = "the keys of a NATURAL join of a source that is unknown".to_string();
                keys.push(Paired { sides: [Seen::Unknown, Seen::Unknown], missing: Some(missing) });
                continue;
            };
            if merged.iter().any(|(key, _)| *key == name) {
                continue;
            }
            let (left, lacks) = self.side(&name, (self.since.1..right, since..count), found);
            let shown = (right..self.from.shown.len(), count..self.from.sources.len());
            let (other, missing) = self.side(&name, shown, found);
            merged.push((name, [left.clone(), other.clone()]));
            keys.push(Paired { sides: [left, other], missing: lacks.or(missing) });
        }
        if !hides {
            self.merge(merged, right, (kept, first), found);
        }
        keys
    }

    /// What the key `name` is on a side of a join, by the places of what this side shows and of its sources; and why
    /// it is not known, but where a relation is not, whose gap says so, or a function gives the rows of this side,
    /// which reads what they are computed from.
    pub fn side(
        &self,
        name: &Name,
        (shown, sources): (Range<usize>, Range<usize>),
        found: &Queries,
    ) -> (Seen, Option<String>) {
        let is = |shown: &&Shown| shown.name.as_ref() == Some(name) && !found.hides(&shown.seen);
        let named: Vec<Seen> = self.from.shown[shown].iter().filter(is).map(|shown| shown.seen.clone()).collect();
        let shows = !named.is_empty();
        if let Some(seen) = found.meant(named) {
            return (seen, None);
        }
        let untold = |source: &Source| matches!(source.columns.all, Err(Some(_))) || found.gives_rows(source);
        let unknown = self.from.sources[sources].iter().any(|at| untold(&found.sources[*at]));
        let missing = format!("the key {name} is no column of a side of its join");
        (Seen::Unknown, (shows || !unknown).then_some(missing))
    }

    /// Shows `keys`, each once, by its name, in the place of what it is on the two sides of a join, the right one
    /// shown from the place `right` on: of each column of that name, where a side does not say which one.
    pub fn merge(
        &mut self,
        keys: Vec<(Name, [Seen; 2])>,
        mut right: usize,
        (kept, first): (Unmatched, bool),
        found: &Queries,
    ) {
        let (since, shown) = (self.since.1, &mut self.from.shown);
        for (rank, (name, sides)) in keys.into_iter().enumerate() {
            let is = |shown: &Shown, side: &Seen| !found.hides(&shown.seen) && shown.is(&name, side);
            let left = shown[since..right].iter().position(|shown| is(shown, &sides[0])).map(|at| since + at);
            let at = if first { since + rank } else { left.unwrap_or(right) };
            let spelled = left.map_or(Some(name.clone()), |left| shown[left].name.clone());
            let others = shown.split_off(since);
            let (before, after) = others.split_at(right - since);
            shown.extend(before.iter().filter(|shown| !is(shown, &sides[0])).cloned());
            // The key stands among those of the left side.
            right = shown.len() + 1;
            shown.extend(after.iter().filter(|shown| !is(shown, &sides[1])).cloned());
            let seen = Seen::Merged(kept, Box::new(sides));
            shown.insert(at.min(right - 1), Shown { name: spelled, seen });
        }
    }
}

impl Step {
    /// The steps among `queries`, those of a tree parsed from `sql`, in the order of their places, those
    /// without one last; and the index among them of each query that is one.
    pub fn of_queries(queries: &Queries, sql: &Sql) -> (Vec<Step>, Vec<Option<usize>>) {
        let words = LazyCell::new(|| Words::read(sql.text, sql.dialect));
        let starts = Place::starts(&sql.chars);
        let step = |query: &Queried| {
            let place = Step::opens(query, queries, &words).map(|at| Place::at(&starts, at));
            let columns = query.names().known;
            Some(Step { kind: query.kind?, name: query.name.clone(), place, path: query.path.clone(), columns })
        };
        let found: Vec<Option<Step>> = queries.all.iter().map(step).collect();
        let steps = Step::merged(found.iter().flatten().cloned().collect());
        let at = |found: Option<Step>| steps.iter().position(|step| found.as_ref().is_some_and(|found| step.is(found)));
        let indices = found.into_iter().map(at).collect();
        (steps, indices)
    }

    /// The offset at which `query`, one of `queries`, stands in the text of `words`: a CTE at its name; a list
    /// of `VALUES` at this word, the last before its name or the first name in it; any other at the `SELECT`
    /// that opens it, or at the `FROM` with which DuckDB's may begin, as [`workaround::unplaced_queries`]
    /// finds it before the first name that its own query writes.
    pub fn opens(query: &Queried, queries: &Queries, words: &Words) -> Option<usize> {
        let named = query.named.and_then(|name| name.span).map(|span| span.start);
        if query.kind == Some(StepKind::Cte) {
            return named;
        }
        if matches!(query.node, Expression::Values(_)) {
            return workaround::unplaced_values(words, named.or_else(|| queries.first_name(query))?);
        }
        workaround::unplaced_queries(words, queries.first_name(query)?)
    }
}
