// SPDX-License-Identifier: EUPL-1.2
//! The tree of a query read into the queries that it holds: what each reads, which of them are
//! steps, and the names of its output columns.

use std::cell::LazyCell;
use std::ops::Range;

use polyglot_sql::TokenType;
use polyglot_sql::expressions::{Expression, Identifier, Join, JoinKind, JoinedTable, LateralView, Literal, Sample};
use polyglot_sql::expressions::{Select, Star, TableRef, Values, With};
use polyglot_sql::traversal::ExpressionWalk;

use crate::engine::naming::parenthesized;
use crate::engine::query::{
    Body, Condition, From, Heading, Named, Operation, Origins, Output, Paired, Queried, Queries, Seen, Shown, Source,
    Stand, Unmatched, Value,
};
use crate::engine::scoped::{ScopeKind, ScopePath};
use crate::engine::sql::Sql;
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
    kind: Option<ScopeKind>,
    parent: Option<usize>,
    name: Option<&'t Identifier>,
    list: &'t [Identifier],
    clause: String,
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
        nesting.query(tree, Held::default());
        nesting.found
    }

    /// Reads `node`, a query, as what `held` says that it is, and gives its index. The CTEs of its own
    /// `WITH` are in scope in it alone.
    fn query(&mut self, node: &'t Expression, held: Held<'t>) -> usize {
        let nodes: Vec<&Expression> = parenthesized(node).collect();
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
            }
        }
        nodes.into_iter().for_each(|node| self.subqueries(index, node));
        self.ctes.truncate(scope);
        index
    }

    /// Adds `core`, a query that `held` says what it is, before it is read, and gives its index. A set
    /// operation that is a branch of another is no step.
    pub fn hold(&mut self, core: &'t Expression, held: &Held<'t>) -> usize {
        let index = self.found.all.len();
        let paired = held.kind == Some(ScopeKind::Branch) && Operation::of(core).is_some();
        let above = held.parent.map(|parent| &self.found.all[parent]);
        let path = match (above, held.kind) {
            (Some(above), Some(kind)) => above.path.child(kind, index),
            (Some(above), None) => above.path.clone(),
            (None, _) => ScopePath::default(),
        };
        let within = held.within.clone().or_else(|| above?.within.clone());
        self.found.all.push(Queried {
            kind: if paired { None } else { held.kind },
            name: held.name.and_then(|name| self.sql.name(name)),
            path,
            clause: held.clause.clone(),
            within,
            node: core,
            around: Vec::new(),
            named: held.name,
            body: Body::Unread,
            from: From::default(),
            columns: Heading::default(),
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
        self.found.all[index].columns = self.relisted(columns, list, |column, name| column.name = name);
    }

    /// Tells that nothing reads `core`, the query at `index`, a form unknown here, and keeps the relations that
    /// it names, which it reads all the same.
    pub fn unread(&mut self, index: usize, core: &'t Expression) {
        self.found.unknown.push(core.variant_name());
        let mut joining = Joining::default();
        let within = core.dfs().filter(|node| !std::ptr::eq(*node, core));
        let tables = within.filter(|node| matches!(node, Expression::Table(_)));
        tables.for_each(|table| self.source(index, table, "FROM", &mut joining));
        self.found.all[index].from = joining.from;
    }

    /// Reads `select`, the query at `index`, and gives its output columns.
    pub fn select(&mut self, index: usize, select: &'t Select) -> Heading<Output<'t>> {
        self.with(index, select.with.as_ref());
        self.found.all[index].body = Body::Select(select);
        let mut joining = Joining::default();
        for node in select.from.iter().flat_map(|from| &from.expressions) {
            joining.since = (self.found.sources.len(), joining.from.shown.len());
            self.source(index, node, "FROM", &mut joining);
        }
        self.joins(index, (&select.joins, &select.lateral_views), None, &mut joining);
        let columns = self.listed(&select.expressions, &joining.from);
        self.found.all[index].from = joining.from;
        columns
    }

    /// Reads `values`, the query at `index`, and gives its columns, as the dialect names them.
    pub fn values(&mut self, index: usize, values: &'t Values) -> Heading<Output<'t>> {
        self.found.all[index].body = Body::Plain;
        let rows: Vec<_> = values.expressions.iter().map(|row| &row.expressions).collect();
        let count = rows.iter().map(|row| row.len()).max().unwrap_or(0);
        let column = |at: usize| Output {
            name: self.sql.dialect.name_of_value(at),
            value: Value::Each(rows.iter().filter_map(|row| row.get(at)).collect()),
        };
        Heading::whole((0..count).map(column).collect())
    }

    /// Reads `core`, the query at `index`, a table or a join in parentheses, and gives its columns: all that
    /// it shows.
    pub fn whole(&mut self, index: usize, core: &'t Expression) -> Heading<Output<'t>> {
        self.found.all[index].body = Body::Plain;
        let mut joining = Joining::default();
        match core {
            Expression::JoinedTable(joined) => self.joined(index, joined, "FROM", &mut joining),
            _ => self.source(index, core, "FROM", &mut joining),
        }
        let Heading { known, all } = joining.from.starred(&self.found);
        self.found.all[index].from = joining.from;
        let known = known.into_iter().map(|(name, seen)| Output { name, value: Value::Listed(seen) });
        Heading { known: known.collect(), all }
    }

    /// Whether the query that `held` says what it is, a CTE, may read itself by its name.
    fn recursive(&self, held: &Held) -> bool {
        let with = held.parent.filter(|_| held.kind == Some(ScopeKind::Cte));
        let with = with.and_then(|parent| self.found.all[parent].with());
        with.is_some_and(|with| with.recursive || self.sql.dialect.recursive_unmarked())
    }

    /// Reads the CTEs of `with`, that of the query at `index`, each in the scope of those before it.
    pub fn with(&mut self, index: usize, with: Option<&'t With>) {
        for cte in with.iter().flat_map(|with| &with.ctes) {
            let (kind, parent, name) = (Some(ScopeKind::Cte), Some(index), Some(&cte.alias));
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
        first.sets.push((index, list));
        let recursive = first.recursive.clone();
        let held = Held { kind: Some(ScopeKind::Branch), parent: Some(index), ..Held::default() };
        self.first = first;
        let left = self.query(operation.branches[0], held.clone());
        self.first = First::default();
        self.ctes.extend(recursive);
        let branches = [left, self.query(operation.branches[1], held)];
        self.found.all[index].columns = self.branches(branches[0], Some(branches[1]), (operation.by_name, list));
        self.found.all[index].body = Body::Set { filters: operation.filters, branches };
    }

    /// The output columns of a set operation of the queries at `first` and at `second`, none while it is
    /// not read, the columns paired by name or by place; the first branch names them, but for the first
    /// ones, which `list` names.
    fn branches(
        &self,
        first: usize,
        second: Option<usize>,
        (by_name, list): (bool, &[Identifier]),
    ) -> Heading<Output<'t>> {
        let left = self.found.all[first].names();
        let right = second.map(|second| self.found.all[second].names());
        let right = right.unwrap_or_else(|| Heading::whole(Vec::new()));
        let all = left.all.and(if by_name { right.all.clone() } else { Ok(()) });
        if all.is_err() {
            return Heading { known: Vec::new(), all };
        }
        let right = if right.all.is_ok() { &right.known[..] } else { &[] };
        let columns = Heading::whole(Output::paired(&left.known, right, by_name));
        self.relisted(columns, list, |column, name| column.name = name)
    }

    /// Reads the queries of the expressions that `node`, the query at `index` or a part of it, holds, but
    /// those that are read, as a step of its `WITH` or of its `FROM`.
    pub fn subqueries(&mut self, index: usize, node: &'t Expression) {
        for child in node.children() {
            if self.found.at(child).is_some() {
                continue;
            }
            if matches!(child, Expression::Select(_) | Expression::Subquery(_)) || Operation::of(child).is_some() {
                let items = if self.sql.dialect.reads_aliases() { usize::MAX } else { 0 };
                let within = Some(Stand { query: index, sees: None, items });
                let (kind, parent) = (Some(ScopeKind::Subquery), Some(index));
                self.query(child, Held { kind, parent, within, ..Held::default() });
            } else {
                self.subqueries(index, child);
            }
        }
    }

    /// Reads `joins` and the lateral views after them, of the query at `index`, into `joining`; each join is
    /// the clause `clause` or, without one, that of its place.
    fn joins(
        &mut self,
        index: usize,
        (joins, views): (&'t [Join], &'t [LateralView]),
        clause: Option<&str>,
        joining: &mut Joining<'t>,
    ) {
        for (at, join) in joins.iter().enumerate() {
            self.join(index, join, clause.map_or_else(|| format!("joins[{at}]"), str::to_string), joining);
        }
        for view in views {
            let named = view.column_aliases.iter().map(|name| self.sql.name(name)).collect();
            let parts = view.table_alias.iter().filter_map(|name| self.sql.name(name)).collect();
            let clause = clause.unwrap_or("LATERAL VIEW");
            let mut source = self.function(index, &view.this, Alias { parts, listed: named, at: None }, clause);
            if !view.column_aliases.is_empty() {
                // The list of a lateral view names all its columns.
                source.columns.known.pop();
                source.columns.all = Ok(());
            }
            self.add(source, joining);
        }
    }

    /// Reads `join`, of the query at `index` and the clause `clause`, into `joining`: its source, its keys,
    /// and the pivots of all that stands since the last comma.
    fn join(&mut self, index: usize, join: &'t Join, clause: String, joining: &mut Joining<'t>) {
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
        joining.lateral = matches!(join.kind, Kind::CrossApply | Kind::OuterApply | Kind::Lateral | Kind::LeftLateral);
        self.source(index, &join.this, &clause, joining);
        joining.lateral = false;
        joining.from.sources[count..].iter().for_each(|at| self.found.sources[*at].hidden = hides);
        let names = if natural {
            joining.common(right, &self.found)
        } else {
            join.using.iter().map(|key| self.sql.name(key)).collect()
        };
        let keys = joining.keys(names, (count, right), kept, self.sql.dialect.keys_first(), &self.found);
        let sees = joining.since.0..self.found.sources.len();
        joining.from.joins.push(Condition { join, clause: clause.clone(), sees, keys });
        for pivot in &join.pivots {
            let since = joining.since;
            let taken = joining.taken();
            let held = Held { parent: Some(index), clause: clause.clone(), ..Held::default() };
            let step = self.hold(pivot, &held);
            self.found.stands(pivot, step);
            self.moved(index, step, &taken);
            if self.sql.dialect.pivots_joins() {
                self.pivoted(step, pivot, taken, &[]);
            } else {
                self.found.unknown.push("a pivot after a join");
                self.found.all[step].from = taken.from;
            }
            joining.since = since;
            self.add(self.pivot_source(step, pivot), joining);
        }
    }

    /// Lets what `taken`, the `FROM` that the query at `to` reads in the place of that at `index`, holds
    /// read the names of the former: its laterals, and the subqueries of its conditions.
    pub fn moved(&mut self, index: usize, to: usize, taken: &Joining<'t>) {
        for source in &taken.from.sources {
            let Origins::Step(step) = self.found.sources[*source].what else { continue };
            let within = self.found.all[step].within.iter_mut();
            within.filter(|stand| stand.query == index).for_each(|stand| stand.query = to);
        }
        for joined in &taken.from.joins {
            joined.join.on.iter().for_each(|on| self.subqueries(to, on));
        }
    }

    /// Reads `joined`, a join in parentheses in the clause `clause` of the query at `index`, into `joining`.
    fn joined(&mut self, index: usize, joined: &'t JoinedTable, clause: &str, joining: &mut Joining<'t>) {
        let since = joining.since;
        joining.since = (self.found.sources.len(), joining.from.shown.len());
        self.source(index, &joined.left, clause, joining);
        self.joins(index, (&joined.joins, &joined.lateral_views), Some(clause), joining);
        joining.since = since;
    }

    /// Reads `node`, a source in the clause `clause` of the query at `index`, into `joining`.
    pub fn source(&mut self, index: usize, node: &'t Expression, clause: &str, joining: &mut Joining<'t>) {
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
    pub fn held(&mut self, index: usize, node: &'t Expression, clause: &str, lateral: bool) -> Source {
        if let Some((value, alias)) = self.walk(node) {
            return self.function(index, value, alias, clause);
        }
        let held = Held { parent: Some(index), clause: clause.to_string(), ..Held::default() };
        if matches!(node, Expression::Pivot(_) | Expression::Unpivot(_)) {
            let step = self.query(node, held);
            return self.pivot_source(step, node);
        }
        let Some((node, held)) = self.derived(node, held, lateral) else { return self.called(index, node, clause) };
        let step = self.query(node, held);
        let query = &self.found.all[step];
        let (parts, columns) = (query.name.iter().cloned().collect(), query.names());
        Source { parts, what: Origins::Step(step), columns, hidden: false }
    }

    /// The query that `node`, in a `FROM`, holds, with `held` completed by its alias and the list after it;
    /// none where it holds no query. A derived table may read the names of the sources before it where it says
    /// so, or where its join is `lateral`.
    pub fn derived(&self, node: &'t Expression, held: Held<'t>, lateral: bool) -> Option<(&'t Expression, Held<'t>)> {
        Some(match node {
            Expression::Subquery(derived) => {
                let sees = Some(0..self.found.sources.len());
                let before = held.parent.map(|query| Stand { query, sees, items: 0 });
                let within = before.filter(|_| derived.lateral || lateral);
                let (kind, name) = (Some(ScopeKind::DerivedTable), derived.alias.as_ref());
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

    /// The value that `node` walks into, and its alias, where it is Redshift's `UNPIVOT o.a AS v AT z`, whose
    /// two names the parser keeps as one.
    pub fn walk(&self, node: &'t Expression) -> Option<(&'t Expression, Alias)> {
        let Expression::Pivot(walk) = node else { return None };
        if !walk.unpivot || !self.sql.dialect.navigates() {
            return None;
        }
        let names = walk.alias.iter().flat_map(|alias| alias.name.split(" AT "));
        let mut names = names.map(|name| self.spelled(name, false).or_else(|| self.spelled(name, true)));
        let parts = names.next().flatten().into_iter().collect();
        Some((&walk.this, Alias { parts, listed: names.collect(), at: None }))
    }

    /// Adds `source` to `joining`, which shows its columns after the others.
    pub fn add(&mut self, source: Source, joining: &mut Joining<'t>) {
        let at = self.found.sources.len();
        let columns = source.columns.known.iter().enumerate();
        let shown = columns.map(|(column, name)| Shown { name: name.clone(), seen: Seen::Column(at, column) });
        joining.from.shown.extend(shown);
        joining.from.sources.push(at);
        self.found.sources.push(source);
    }

    /// The source that `node`, the table `table` in the clause `clause` of the query at `index`, is, by its
    /// alias and the list after it: in Redshift, a walk into a value of a source before it in `joining`,
    /// which its first part names; the relation that Snowflake's `IDENTIFIER` names; else what its name names.
    fn table(
        &mut self,
        index: usize,
        (node, table): (&'t Expression, &'t TableRef),
        (alias, list): (Option<&Identifier>, &[Identifier]),
        clause: &str,
        joining: &Joining<'t>,
    ) -> Source {
        self.sampled(table.table_sample.as_deref());
        let first = table.catalog.as_ref().or(table.schema.as_ref()).and_then(|part| self.sql.name(part));
        let alias = alias.map(|alias| self.sql.name(alias).into_iter().collect::<Vec<_>>());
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
            return self.function(index, node, Default::default(), clause);
        };
        source.parts = alias.unwrap_or(source.parts);
        source.columns = self.relisted(source.columns, list, |column, name| *column = name);
        source
    }

    /// The source that the name `table` names: the CTE in scope of that name, where it is of one part, or a
    /// relation; none where the parser made it.
    pub fn relation(&self, table: &TableRef) -> Option<Source> {
        let named = self.sql.name(&table.name);
        let one = table.schema.is_none() && table.catalog.is_none();
        let cte = self.ctes.iter().rev().find(|(name, _)| one && Some(name) == named.as_ref());
        if let Some((name, step)) = cte {
            let columns = self.found.all[*step].names();
            return Some(Source { parts: vec![name.clone()], what: Origins::Step(*step), columns, hidden: false });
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
        Source { parts, what: Origins::Relation(relation, columns), columns: Heading { known, all }, hidden: false }
    }

    /// The relation that `call`, Snowflake's `IDENTIFIER` or `TABLE` of a string, names, if it is one.
    fn identified(&self, call: &Expression) -> Option<Source> {
        let Expression::Function(function) = call else { return None };
        let named = ["identifier", "table"].contains(&&*function.name.to_lowercase());
        let [Expression::Literal(literal)] = &function.args[..] else { return None };
        let Literal::String(text) = &**literal else { return None };
        let relation = self.sql.dialect.relation_spelled(text, self.sql.defaults);
        Some(self.known(relation.ok().filter(|_| named)?))
    }

    /// The source that `node`, a call in the clause `clause` of the query at `index`, is: the relation that
    /// it names, or a function that gives rows, by its alias and the list after it.
    fn called(&mut self, index: usize, node: &'t Expression, clause: &str) -> Source {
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
                let alias = lateral.alias.iter().filter_map(|alias| self.spelled(alias, lateral.alias_quoted));
                let quoted = lateral.column_aliases_quoted.iter().chain(std::iter::repeat(&false));
                let listed = lateral.column_aliases.iter().zip(quoted);
                let listed = listed.map(|(name, quoted)| self.spelled(name, *quoted)).collect();
                (&lateral.this, Alias { parts: alias.collect(), listed, at: None })
            }
            _ => (node, Alias::default()),
        }
    }

    /// The name that `text` spells, which the parser keeps without its quotes, and whether it had some.
    pub fn spelled(&self, text: &str, quoted: bool) -> Option<Name> {
        let text = if quoted { format!("\"{}\"", text.replace('"', "\"\"")) } else { text.to_string() };
        self.sql.dialect.name_spelled(&text).ok()
    }

    /// The source that `call`, a function that gives rows, or a walk into a value, in the clause `clause` of
    /// the query at `index`, is, by its alias, or its own name without one. It may read the names of the
    /// sources before it; and any column that nothing names is computed from what it reads, as the others are.
    pub fn function(
        &mut self,
        index: usize,
        call: &'t Expression,
        Alias { mut parts, listed, at }: Alias,
        clause: &str,
    ) -> Source {
        let within = Some(Stand { query: index, sees: Some(0..self.found.sources.len()), items: 0 });
        let held = Held { parent: Some(index), clause: clause.to_string(), within, ..Held::default() };
        let step = self.hold(call, &held);
        let (name, reads) = self.reads(step, call, at);
        if parts.is_empty() {
            let last = name.iter().flat_map(|name| name.rsplit('.').next());
            parts = last.filter_map(|name| self.sql.dialect.name_spelled(name).ok()).collect();
        }
        let outputs = listed.into_iter().chain([None]);
        let known = outputs.map(|name| Output { name, value: Value::Computed(reads.clone()) }).collect();
        self.found.all[step].body = Body::Function(name, reads);
        self.found.all[step].columns = Heading { known, all: Err(None) };
        Source { parts, what: Origins::Step(step), columns: self.found.all[step].names(), hidden: false }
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
        self.subqueries(step, call);
        (name, inner.children())
    }

    /// The output columns that `items`, a select list over `from`, gives.
    fn listed(&self, items: &'t [Expression], from: &From<'t>) -> Heading<Output<'t>> {
        let mut columns = Heading::whole(Vec::new());
        for (at, item) in items.iter().enumerate() {
            let item = if let Expression::Annotated(annotated) = item { &annotated.this } else { item };
            match item {
                Expression::Star(star) => {
                    let Heading { known, all } = self.starred(at, star, from);
                    columns.known.extend(known);
                    columns.all = columns.all.and(all);
                }
                _ => columns.known.push(Output { name: self.named(item, from), value: Value::Item(at, item) }),
            }
        }
        columns
    }

    /// The output columns that `star`, the item at `at` of a select list over `from`, stands for: all that
    /// the sources show, or those of the one that it names, but for those that it leaves out.
    fn starred(&self, at: usize, star: &'t Star, from: &From<'t>) -> Heading<Output<'t>> {
        let shown = match &star.table {
            None => from.starred(&self.found),
            Some(table) => from.starred_of(self.sql.name(table), &self.found),
        };
        let known = shown.known.into_iter().filter(|(name, _)| self.stars(star, name));
        Heading { known: known.map(|(name, seen)| self.restarred((at, star), name, seen)).collect(), all: shown.all }
    }

    /// The output column that `star`, the item at `at` of a select list, gives for `seen`, whose name is
    /// `name`: its value the one that its `REPLACE` gives, if any, and its name that of its `RENAME`.
    pub fn restarred(&self, (at, star): (usize, &'t Star), name: Option<Name>, seen: Seen) -> Output<'t> {
        let is = |other: &Identifier| name.is_some() && name == self.sql.name(other);
        let replaced = star.replace.iter().flatten().find(|alias| is(&alias.alias));
        let renamed = star.rename.iter().flatten().find(|(from, _)| is(from)).map(|(_, to)| self.sql.name(to));
        let value = replaced.map_or(Value::Listed(seen), |alias| Value::Item(at, &alias.this));
        Output { name: renamed.unwrap_or(name), value }
    }

    /// Whether `star` lists the column `name`, by its `EXCEPT` and its `ILIKE`.
    pub fn stars(&self, star: &Star, name: &Option<Name>) -> bool {
        let liked = star.ilike.as_ref().is_none_or(|like| name.as_ref().is_some_and(|name| name.ilike(like)));
        let mut left_out = star.except.iter().flatten().map(|other| self.sql.name(other));
        liked && !left_out.any(|other| other.is_some() && other == *name)
    }

    /// The name that `item`, of a select list over `from`, gives its column: its alias, or that of the
    /// column that it is, its relation named by several parts or not; none for any other.
    fn named(&self, item: &Expression, from: &From) -> Option<Name> {
        match item {
            Expression::Alias(alias) => self.sql.name(&alias.alias).or_else(|| {
                // T-SQL's `N'x' = a`, whose alias `workaround::strings_aliased` makes.
                let made = Expression::Identifier(alias.alias.clone());
                self.sql.dialect.generated(&made).ok().and_then(|text| self.spelled(&text, false))
            }),
            Expression::Column(column) => self.sql.name(&column.name),
            Expression::Dot(_) => {
                let mut parts = self.sql.path(item)?;
                let name = parts.pop();
                let mut sources = from.sources.iter();
                name.filter(|_| sources.any(|at| self.found.sources[*at].parts.ends_with(&parts)))
            }
            _ => None,
        }
    }

    /// `columns`, the first of them named as `list` says, by position, by `rename`; none known where others
    /// are not, since nobody can tell then which come first.
    pub fn relisted<T>(
        &self,
        mut columns: Heading<T>,
        list: &[Identifier],
        rename: impl Fn(&mut T, Option<Name>),
    ) -> Heading<T> {
        if !list.is_empty() && columns.all.is_err() {
            columns.known.clear();
        }
        columns.known.iter_mut().zip(list).for_each(|(column, given)| rename(column, self.sql.name(given)));
        columns
    }

    /// The columns of the sources of the query at `index` that the names in `nodes` name.
    pub fn columns_named(&self, index: usize, nodes: &[&Expression]) -> Vec<Seen> {
        let stand = Stand { query: index, sees: None, items: 0 };
        let named = nodes.iter().flat_map(|node| self.found.names_in(node));
        let seen = named.filter_map(|name| match self.found.named(&stand, &self.sql.path(name)?) {
            Named::Column(seen, _) => Some(seen),
            _ => None,
        });
        seen.collect()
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

    /// The names that both sides of a `NATURAL` join show, the right one from the place `right` on, in the
    /// order of the left one; one that is none where a side is unknown.
    pub fn common(&self, right: usize, found: &Queries) -> Vec<Option<Name>> {
        let mut since = self.from.sources.iter().filter(|at| **at >= self.since.0);
        if since.any(|at| found.sources[*at].columns.all.is_err()) {
            return vec![None];
        }
        let shown = &self.from.shown;
        let named = |one: &&Shown| {
            one.name.is_some() && !found.hides(&one.seen) && shown[right..].iter().any(|other| other.name == one.name)
        };
        shown[self.since.1..right].iter().filter(named).map(|shown| shown.name.clone()).collect()
    }

    /// The keys `names` of a join, whose right side begins at `count` among the sources and at `right` among
    /// what they show, and which keeps the rows that `kept` says: each looked up on both sides, then shown
    /// as one, before the other columns since the last comma where the keys come `first`, else in the place
    /// of the left one; as it is on the left where the join hides its right side.
    pub fn keys(
        &mut self,
        names: Vec<Option<Name>>,
        (count, right): (usize, usize),
        kept: Unmatched,
        first: bool,
        found: &Queries,
    ) -> Vec<Paired> {
        let (mut keys, mut merged) = (Vec::new(), Vec::new());
        let since = self.from.sources.iter().position(|at| *at >= self.since.0).unwrap_or(count);
        let hides = self.from.sources[count..].iter().any(|at| found.sources[*at].hidden);
        for name in names {
            let Some(name) = name else {
                let missing = "the keys of a NATURAL join of a source that is unknown".to_string();
                keys.push(Paired { sides: [Seen::Unknown, Seen::Unknown], missing: Some(missing) });
                continue;
            };
            let (left, lacks) = self.side(&name, (self.since.1..right, since..count), false, found);
            let shown = (right..self.from.shown.len(), count..self.from.sources.len());
            let (other, missing) = self.side(&name, shown, hides, found);
            merged.push((name, Seen::Merged(kept, Box::new([left.clone(), other.clone()]))));
            keys.push(Paired { sides: [left, other], missing: lacks.or(missing) });
        }
        if !hides {
            self.merge(merged, right, first, found);
        }
        keys
    }

    /// What the key `name` is on a side of a join, by the places of what this side shows and of its sources,
    /// `hidden` or not; and why it is not known, where all the columns of this side are.
    pub fn side(
        &self,
        name: &Name,
        (shown, sources): (Range<usize>, Range<usize>),
        hidden: bool,
        found: &Queries,
    ) -> (Seen, Option<String>) {
        let is = |shown: &&Shown| shown.name.as_ref() == Some(name) && found.hides(&shown.seen) == hidden;
        let mut named = self.from.shown[shown].iter().filter(is);
        let first = named.next();
        if let (Some(shown), None) = (first, named.next()) {
            return (shown.seen.clone(), None);
        }
        let unknown = self.from.sources[sources].iter().any(|at| found.sources[*at].columns.all.is_err());
        let missing = format!("the key {name} is no column of a side of its join");
        (Seen::Unknown, (first.is_some() || !unknown).then_some(missing))
    }

    /// Shows `keys`, each once, by its name, in the place of the columns of that name of the two sides of a
    /// join, the right one shown from the place `right` on.
    pub fn merge(&mut self, keys: Vec<(Name, Seen)>, right: usize, first: bool, found: &Queries) {
        let (since, shown) = (self.since.1, &mut self.from.shown);
        for (rank, (name, seen)) in keys.into_iter().enumerate() {
            let is = |shown: &Shown| shown.name.as_ref() == Some(&name) && !found.hides(&shown.seen);
            let left = shown[since..right].iter().position(is).map(|at| since + at);
            let at = if first { since + rank } else { left.unwrap_or(right) };
            let spelled = left.map_or(Some(name.clone()), |left| shown[left].name.clone());
            let mut place = 0;
            shown.retain(|shown| {
                place += 1;
                place <= since || !is(shown)
            });
            shown.insert(at.min(shown.len()), Shown { name: spelled, seen });
        }
    }
}

impl From<'_> {
    /// The columns that a `*` over all the sources lists.
    pub fn starred(&self, found: &Queries) -> Heading<(Option<Name>, Seen)> {
        let shown = self.shown.iter().filter(|shown| !found.hides(&shown.seen));
        let sources = self.sources.iter().map(|at| &found.sources[*at]).filter(|source| !source.hidden);
        let all = sources.map(|source| source.columns.all.clone()).find(Result::is_err).unwrap_or(Ok(()));
        Heading { known: shown.map(|shown| (shown.name.clone(), shown.seen.clone())).collect(), all }
    }

    /// The columns that a `*` over the source that `table` names lists, none known where none is.
    pub fn starred_of(&self, table: Option<Name>, found: &Queries) -> Heading<(Option<Name>, Seen)> {
        let is = |at: &&usize| table.is_some() && found.sources[**at].parts.last() == table.as_ref();
        let Some(at) = self.sources.iter().find(is) else { return Heading::default() };
        let columns = &found.sources[*at].columns;
        let known = columns.known.iter().enumerate();
        let known = known.map(|(column, name)| (name.clone(), Seen::Column(*at, column))).collect();
        Heading { known, all: columns.all.clone() }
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
            Some(Step { kind: query.kind?, name: query.name.clone(), place, scope: query.path.clone(), columns })
        };
        let found: Vec<Option<Step>> = queries.all.iter().map(step).collect();
        let steps = Step::merged(found.iter().flatten().cloned().collect());
        let at = |found: Option<Step>| steps.iter().position(|step| Some(step) == found.as_ref());
        let indices = found.into_iter().map(at).collect();
        (steps, indices)
    }

    /// The offset at which `query`, one of `queries`, stands in the text of `words`: a CTE at its name; a list
    /// of `VALUES` at this word, the last before its name or the first name in it; any other at the `SELECT`
    /// that opens it, or at the `FROM` with which DuckDB's may begin, as [`workaround::unplaced_queries`]
    /// finds it before the first name that its own query writes.
    pub fn opens(query: &Queried, queries: &Queries, words: &Words) -> Option<usize> {
        let named = query.named.and_then(|name| name.span).map(|span| span.start);
        if query.kind == Some(ScopeKind::Cte) {
            return named;
        }
        if matches!(query.node, Expression::Values(_)) {
            let before = named.or_else(|| queries.first_name(query))?;
            let mut before = words.tokens[..words.at(before)].iter().rev();
            return before.find(|token| token.token_type == TokenType::Values).map(|token| token.span.start);
        }
        workaround::unplaced_queries(words, queries.first_name(query)?)
    }
}
