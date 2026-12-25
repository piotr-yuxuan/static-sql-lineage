// SPDX-License-Identifier: EUPL-1.2
//! The routes through the steps of a write's query from a column that it reads to a column that it
//! gives.

use polyglot_sql::expressions::{Column, Expression};
use polyglot_sql::scope::{Scope, SourceInfo, SourceKind, walk_in_scope};
use polyglot_sql::traversal::ExpressionWalk;

use crate::catalog::Catalog;
use crate::edge::{End, Hop, Kind, Paths};
use crate::engine::naming::query_of;
use crate::engine::scoped::{ScopeKind, ScopePath, Scoped, first_name, same};
use crate::relation::RelationName;
use crate::write::{Reach, Step, expressed, filters};

/// The most reads that one search of routes follows, and the most paths that one reference
/// gives: past either, the reference's paths are unknown.
const ROUTES: usize = 1000;

/// What a column of a scope reads: a column of a scope, by that scope's index among the query's and
/// its position there; or a column of a relation, none where nobody can tell which.
#[derive(Clone, PartialEq)]
pub enum Read {
    Scope(usize, usize),
    Relation(Option<End>),
}

impl Read {
    /// Its position, where it is a column of the scope at `scope`.
    pub fn column_of(&self, scope: usize) -> Option<usize> {
        match self {
            Read::Scope(other, column) if *other == scope => Some(*column),
            _ => None,
        }
    }

    /// This read in a search for `parent`: a column of a relation that is not `parent` is one that
    /// nobody tells, so that all those that an expression reads count as one.
    pub fn towards(self, parent: &End) -> Read {
        match self {
            Read::Relation(end) => Read::Relation(end.filter(|end| end == parent)),
            read => read,
        }
    }
}

/// A use of columns in a clause: the path of the clause's scope; the offset of the reference to a
/// column that it writes, none where the engine gives none; and its expression path,
/// polyglot-sql's.
#[derive(Clone)]
pub struct ClauseUse<'a> {
    pub path: ScopePath,
    pub at: Option<usize>,
    pub expression: &'a str,
}

/// The routes of a query, by its reach, against a catalog: its scopes, prepared for paths, the
/// outermost query's first, none where they are not prepared; its steps; and, for each scope, the
/// index of the step that it is, if any.
pub struct Routes<'r> {
    reach: &'r Reach,
    catalog: &'r Catalog,
    scopes: Vec<Scoped<'r>>,
    steps: &'r [Step],
    step_of: Vec<Option<usize>>,
}

impl<'r> Routes<'r> {
    /// The routes of the query whose reach is `reach`, against `catalog`.
    pub fn of(reach: &'r Reach, catalog: &'r Catalog) -> Routes<'r> {
        // The prepared query's text is not kept: its scopes are known by their paths alone.
        let scopes = reach.scoped.as_ref().map_or_else(Vec::new, |root| Scoped::all(root, None));
        let steps = reach.steps.as_deref().unwrap_or_default();
        let step_of = scopes.iter().map(|scoped| steps.iter().position(|step| step.scope == scoped.path)).collect();
        Routes { reach, catalog, scopes, steps, step_of }
    }

    /// The paths through which `parent`, which a reference of the engine reads, reaches the
    /// output column at `index`: for a projection's reference, each route down from that output
    /// column to the parent; for that of a use, `used`, each route down from what its clause
    /// reads, then each of [`Routes::onwards`]. A route through no step is no path. No path where
    /// the query has no step; none where its steps are not read, the preparation failed, no column
    /// is at the reference's offset, no route reaches the parent, or one search follows more than
    /// [`ROUTES`] reads, or the reference gives more than [`ROUTES`] paths.
    pub fn paths(&self, index: usize, parent: &End, used: Option<&ClauseUse>) -> Paths {
        if self.scopes.is_empty() {
            return self.reach.steps.as_ref()?.is_empty().then(Vec::new);
        }
        let (starts, onwards) = self.sides(Read::Scope(0, self.reach.order[index]), parent, used)?;
        let down = self.down(starts, parent)?;
        if !(1..=ROUTES).contains(&(down.len() * onwards.len())) {
            return None;
        }
        let paths = down.iter().flat_map(|down| onwards.iter().map(move |on| [&down[..], on].concat()));
        Some(paths.filter(|path| !path.is_empty()).collect())
    }

    /// The two sides of the routes of a reference of `parent` to `child`, an output column: what
    /// they start from, down to `parent`, and how they go on from there, up to `child`: `child`
    /// itself and nothing for a projection's reference; for that of a use, `used`, what its clause
    /// reads, and [`Routes::onwards`].
    pub fn sides(&self, child: Read, parent: &End, used: Option<&ClauseUse>) -> Option<(Vec<Read>, Vec<Vec<Hop>>)> {
        match used {
            None => Some((vec![child], vec![Vec::new()])),
            Some(used) => Some((self.read_by(used)?, self.onwards(child, parent, &used.path)?)),
        }
    }

    /// The hops of each route down from one of `starts` to `parent`; none where a search gives
    /// none.
    pub fn down(&self, starts: Vec<Read>, parent: &End) -> Option<Vec<Vec<Hop>>> {
        let read_of_parent = Read::Relation(Some(parent.clone()));
        let mut found = Vec::new();
        for start in starts {
            let routes = self.search(start, parent, &|read| (*read == read_of_parent).then_some(0))?;
            found.extend(routes.into_iter().map(|(hops, _)| hops));
        }
        Some(found)
    }

    /// What the clause of `used` reads: the column that it writes at the reference's offset, or,
    /// with no offset, the first column of each subquery that its scope holds; none where it
    /// writes no column there.
    pub fn read_by(&self, used: &ClauseUse) -> Option<Vec<Read>> {
        let Some(at) = used.at else {
            let held =
                self.scopes.iter().enumerate().filter(|(_, held)| held.path.holder().as_ref() == Some(&used.path));
            return Some(held.map(|(scope, _)| Read::Scope(scope, 0)).collect());
        };
        let written = self.scopes[0].scope.expression.dfs().find_map(|node| match node {
            Expression::Column(column) if first_name(node) == Some(at) => Some(column),
            _ => None,
        });
        Some(vec![self.resolve(&used.path, written?)])
    }

    /// The routes on from the rows of the scope at `path`, whose clause holds a use, to `child`, an
    /// output column: where that scope is a step, a hop `rows` to each of its columns through which
    /// the value of `child` comes, and the rest of that route; else to the step's rows, then those
    /// of the scope whose clause holds it, where it is a subquery, in turn. None where a search,
    /// one for `parent`, which the use reads, gives none.
    pub fn onwards(&self, child: Read, parent: &End, path: &ScopePath) -> Option<Vec<Vec<Hop>>> {
        let (mut passed, mut holder) = (Vec::new(), Some(path.clone()));
        while let Some((scope, step)) = holder.as_ref().and_then(|path| self.step(path)) {
            let routes = self.search(child.clone(), parent, &|read| read.column_of(scope))?;
            if !routes.is_empty() {
                let rows = |column| self.hop(step, Some(column), Kind::Rows);
                return Some(routes.into_iter().map(|(on, at)| [&passed[..], &[rows(at)], &on].concat()).collect());
            }
            passed.push(self.hop(step, None, Kind::Rows));
            holder = holder.and_then(|path| path.holder());
        }
        Some(vec![passed])
    }

    /// The index of the scope at `path`.
    fn scope(&self, path: &ScopePath) -> Option<usize> {
        self.scopes.iter().position(|scoped| scoped.path == *path)
    }

    /// The index of the scope at `path` and that of the step that it is; none for no step.
    pub fn step(&self, path: &ScopePath) -> Option<(usize, usize)> {
        let scope = self.scope(path)?;
        Some((scope, self.step_of[scope]?))
    }

    /// The hop of `kind` at `column` of the step at `step`, by its position, or at the step's rows.
    fn hop(&self, step: usize, column: Option<usize>, kind: Kind) -> Hop {
        let column = column.and_then(|at| self.steps[step].columns.get(at).cloned().flatten());
        Hop { step, column, kind }
    }

    /// Each route down from `from` to a read of which `reached` says so: its hops from the side of
    /// that read, one for each column of a step that it goes through, of the kind with which the
    /// column is reached, and what `reached` gives. A scope that is no step, a branch that is
    /// itself a set operation, gives its kind to the hop of the step that holds it. A route visits
    /// a column once. None past [`ROUTES`] reads, each from a column to one that [`Routes::reads`]
    /// gives.
    pub fn search(
        &self,
        from: Read,
        parent: &End,
        reached: &dyn Fn(&Read) -> Option<usize>,
    ) -> Option<Vec<(Vec<Hop>, usize)>> {
        let (mut pending, mut found) = (vec![(from, Vec::new(), Vec::new())], Vec::new());
        for _ in 0..ROUTES {
            let Some((read, hops, seen)) = pending.pop() else { return Some(found) };
            match (reached(&read), read) {
                (Some(at), _) => found.push((hops, at)),
                (None, Read::Scope(scope, at)) if !seen.contains(&(scope, at)) => {
                    let seen = [&seen[..], &[(scope, at)]].concat();
                    for (read, kind) in self.reads(scope, at, parent) {
                        let own = self.step_of[scope].map(|step| self.hop(step, Some(at), kind));
                        let mut hops: Vec<Hop> = own.into_iter().chain(hops.iter().cloned()).collect();
                        hops.iter_mut().take(1).for_each(|hop| hop.kind = hop.kind.max(kind));
                        pending.push((read, hops, seen.clone()));
                    }
                }
                _ => {}
            }
        }
        pending.is_empty().then_some(found)
    }

    /// What the column at `at` of the scope at `scope` reads in a search for `parent`, as
    /// [`Read::towards`] gives it, each once, with the kind with which it gives the column: a set
    /// operation's, the column at its position in each branch, rows from the branch that filters
    /// an `INTERSECT` or an `EXCEPT`, else copy; a `SELECT`'s, each column that its item reads and
    /// the first column of each scalar subquery in it, by the kind that [`expressed`] reads of the
    /// item.
    pub fn reads(&self, scope: usize, at: usize, parent: &End) -> Vec<(Read, Kind)> {
        let Scoped { path, scope, .. } = &self.scopes[scope];
        let Expression::Select(select) = query_of(scope) else {
            let branch = |index| {
                let kind = if filters(scope, index) { Kind::Rows } else { Kind::Copy };
                Some((Read::Scope(self.scope(&path.child(ScopeKind::Branch, index))?, at), kind))
            };
            return (0..scope.union_scopes.len()).filter_map(branch).collect();
        };
        let Some(item) = select.expressions.get(at) else { return Vec::new() };
        let mut found = Vec::new();
        for read in walk_in_scope(item, false).filter_map(|node| self.read(path, scope, node)) {
            let read = read.towards(parent);
            if !found.iter().any(|(known, _)| *known == read) {
                found.push((read, expressed(item)));
            }
        }
        found
    }

    /// What `node`, of a select item of `scope`, at `path`, reads, where it is a column or a scalar
    /// subquery.
    pub fn read(&self, path: &ScopePath, scope: &Scope, node: &Expression) -> Option<Read> {
        match node {
            Expression::Column(column) => Some(self.resolve(path, column)),
            Expression::Subquery(subquery) => {
                let index = scope.subquery_scopes.iter().position(|held| same(&held.expression, &subquery.this))?;
                Some(Read::Scope(self.scope(&path.child(ScopeKind::Subquery, index))?, 0))
            }
            _ => None,
        }
    }

    /// What `column`, written in the scope at `path`, reads through the source that
    /// [`Routes::source`] gives: a column of a relation, or that of a step.
    pub fn resolve(&self, path: &ScopePath, column: &Column) -> Read {
        let name = &column.name.name;
        let read = self.source(path, column).and_then(|source| match &source.expression {
            Expression::Table(table) if source.kind == SourceKind::Table => {
                let end = End::of(&RelationName::reported(table), name, &self.reach.relations, self.catalog);
                Some(Read::Relation(end.ok().flatten()))
            }
            Expression::Subquery(subquery) => self.column(&subquery.this, name),
            body => self.column(body, name),
        });
        read.unwrap_or(Read::Relation(None))
    }

    /// The source that qualifies `column` in the scope at `path` or in the nearest scope that holds
    /// it and knows one of that name.
    pub fn source(&self, path: &ScopePath, column: &Column) -> Option<&'r SourceInfo> {
        let name = &column.table.as_ref()?.name;
        let holding = std::iter::once(path.clone()).chain(path.steps().rev().map(|(parent, ..)| parent));
        holding.filter_map(|path| self.scope(&path)).find_map(|at| self.scopes[at].scope.sources.get(name))
    }

    /// The column that the engine reports as `name` of the scope of `body`, a query, where that
    /// scope is a step, by the names of the step's columns.
    fn column(&self, body: &Expression, name: &str) -> Option<Read> {
        let scope = self.scopes.iter().position(|scoped| same(&scoped.scope.expression, body))?;
        let mut columns = self.steps[self.step_of[scope]?].columns.iter();
        let at = columns.position(|known| known.as_ref().is_some_and(|known| known.reported_as(name)))?;
        Some(Read::Scope(scope, at))
    }
}
