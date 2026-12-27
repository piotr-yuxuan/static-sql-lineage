// SPDX-License-Identifier: EUPL-1.2
//! The scopes of a query, as the engine gives them, each with its place among them.

use std::fmt;

use polyglot_sql::expressions::{Expression, Identifier};
use polyglot_sql::scope::{Scope, walk_in_scope};
use polyglot_sql::traversal::ExpressionWalk;
use serde::Serialize;

use crate::engine::naming::{parenthesized, query_of};
use crate::engine::sql::Sql;
use crate::shared::name::Name;

/// What a scope is to the scope that holds it. A step's kind is one of them, but a table
/// function's, as protocol 1 spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeKind {
    Subquery,
    DerivedTable,
    Cte,
    Branch,
    TableFunction,
}

impl ScopeKind {
    /// Each kind with the engine's word for it in a scope's path.
    const WORDS: [(ScopeKind, &str); 5] = [
        (ScopeKind::Subquery, "subqueries"),
        (ScopeKind::DerivedTable, "derived"),
        (ScopeKind::Cte, "ctes"),
        (ScopeKind::Branch, "branches"),
        (ScopeKind::TableFunction, "udtfs"),
    ];

    /// The scopes of this kind that `scope` holds.
    pub fn held(self, scope: &Scope) -> &[Scope] {
        match self {
            ScopeKind::Subquery => &scope.subquery_scopes,
            ScopeKind::DerivedTable => &scope.derived_table_scopes,
            ScopeKind::Cte => &scope.cte_scopes,
            ScopeKind::Branch => &scope.union_scopes,
            ScopeKind::TableFunction => &scope.udtf_scopes,
        }
    }
}

/// The way from the outermost query to a scope: what each scope on it is to the one before, and its
/// index among those of its kind there; none for the outermost query itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopePath(Vec<(ScopeKind, usize)>);

impl ScopePath {
    /// The path that the engine writes `text`, as `root.ctes[0].subqueries[1]`, but for its parts
    /// `expressions[<n>]`, which name the projection that holds a subquery.
    pub fn read(text: &str) -> ScopePath {
        let steps = text.split('.').filter_map(|part| {
            let (word, index) = part.strip_suffix(']')?.split_once('[')?;
            let (kind, _) = ScopeKind::WORDS.into_iter().find(|(_, known)| *known == word)?;
            Some((kind, index.parse().ok()?))
        });
        ScopePath(steps.collect())
    }

    /// The path of the scope of `kind` at `index` in the scope at this path.
    pub fn child(&self, kind: ScopeKind, index: usize) -> ScopePath {
        ScopePath(self.0.iter().copied().chain([(kind, index)]).collect())
    }

    /// The steps of the path from the outermost query, each the path up to it, its kind and its
    /// index.
    pub fn steps(&self) -> impl DoubleEndedIterator<Item = (ScopePath, ScopeKind, usize)> {
        self.0.iter().enumerate().map(|(at, (kind, index))| (ScopePath(self.0[..at].to_vec()), *kind, *index))
    }

    /// The path of the outermost subquery that the path is of or goes through, if any.
    pub fn subquery(&self) -> Option<ScopePath> {
        let at = self.0.iter().position(|(kind, _)| *kind == ScopeKind::Subquery)?;
        Some(ScopePath(self.0[..=at].to_vec()))
    }

    /// The path of the scope whose clause holds the subquery at this path; none where this is not a
    /// subquery's.
    pub fn holder(&self) -> Option<ScopePath> {
        let (parent, kind, _) = self.steps().next_back()?;
        (kind == ScopeKind::Subquery).then_some(parent)
    }

    /// Whether the scope at `other` is the one at this path or is in it.
    pub fn holds(&self, other: &ScopePath) -> bool {
        other.0.starts_with(&self.0)
    }
}

impl fmt::Display for ScopePath {
    /// The path as the engine writes it.
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "root")?;
        for (kind, index) in &self.0 {
            let word = ScopeKind::WORDS.iter().find(|(known, _)| known == kind).map_or("", |(_, word)| word);
            write!(formatter, ".{word}[{index}]")?;
        }
        Ok(())
    }
}

/// A scope of a query, with its path, and the name of the CTE or derived table that it is, or is a
/// branch of.
#[derive(Clone)]
pub struct Scoped<'a> {
    pub path: ScopePath,
    pub scope: &'a Scope,
    pub owner: Option<Name>,
}

impl<'a> Scoped<'a> {
    /// The kind of the step that this scope is: none for the outermost query, a table function and
    /// a branch that is itself a set operation, as `a union b union c` holds `a union b`, whose own
    /// branches are steps.
    pub fn step_kind(&self) -> Option<ScopeKind> {
        let (_, kind, _) = self.path.steps().next_back()?;
        let step = match kind {
            ScopeKind::TableFunction => false,
            ScopeKind::Branch => self.scope.union_scopes.is_empty(),
            _ => true,
        };
        step.then_some(kind)
    }

    /// The offset of the first name that its own query writes, or its first branch's, as
    /// [`first_name`] finds it.
    pub fn first_name(&self) -> Option<usize> {
        let first = std::iter::successors(Some(self.scope), |scope| scope.union_scopes.first()).last()?;
        // A derived table in two pairs of parentheses, a `Paren`, has no place (docs/differences.md).
        let paired = |query: &&Expression| !matches!(query, Expression::Paren(_));
        first_name(parenthesized(query_of(first)).take_while(paired).last()?)
    }

    /// Every scope of `root`, the engine's scopes of a query parsed from `sql`; without a text,
    /// none with the name of its CTE or derived table.
    pub fn all(root: &'a Scope, sql: Option<&Sql>) -> Vec<Scoped<'a>> {
        let (mut pending, mut found) =
            (vec![Scoped { path: ScopePath::default(), scope: root, owner: None }], Vec::new());
        while let Some(scoped) = pending.pop() {
            for (kind, _) in ScopeKind::WORDS {
                pending.extend(kind.held(scoped.scope).iter().enumerate().map(|(at, scope)| {
                    let name = |identifier: &Identifier| sql?.name(identifier);
                    let owner = match (kind, &scope.expression) {
                        (ScopeKind::Cte, Expression::Cte(cte)) => name(&cte.alias),
                        (ScopeKind::DerivedTable, _) => alias_of(scoped.scope, at).and_then(name),
                        (ScopeKind::Branch, _) => scoped.owner.clone(),
                        _ => None,
                    };
                    Scoped { path: scoped.path.child(kind, at), scope, owner }
                }));
            }
            found.push(scoped);
        }
        found
    }
}

/// A use of columns in a clause: the path of the clause's scope; the offset of the reference to a
/// column that it writes, none where the engine gives none; and its expression path,
/// polyglot-sql's, or, for the walk, the words of its clause, but for a join's.
#[derive(Clone)]
pub struct ClauseUse<'a> {
    pub path: ScopePath,
    pub at: Option<usize>,
    pub expression: &'a str,
}

impl ClauseUse<'_> {
    /// The words of the clause of a use that the walk gives: a join's condition is its `ON` or its `USING`.
    pub fn keyword(&self) -> &str {
        match self.expression.strip_prefix("joins[") {
            Some(join) if join.ends_with(".on") => "ON",
            Some(join) if join.ends_with(".using") => "USING",
            Some(_) => "JOIN",
            None => self.expression,
        }
    }
}

/// The identifier of the alias of the derived table at `at` among those of `scope`, with its offset
/// in the SQL: that of the source that holds its query. Its scope keeps that query and the places
/// of its names, which tell apart two equal queries; two that write none are told apart by their
/// order, their aliases' as their scopes'.
pub fn alias_of(scope: &Scope, at: usize) -> Option<&Identifier> {
    let query = &scope.derived_table_scopes[at].expression;
    let twins = scope.derived_table_scopes[..at].iter().filter(|other| same(&other.expression, query));
    let named = scope.sources.values().filter_map(|source| match &source.expression {
        Expression::Subquery(subquery) if same(&subquery.this, query) => subquery.alias.as_ref(),
        _ => None,
    });
    let mut named: Vec<_> = named.collect();
    named.sort_by_key(|alias| alias.span.map(|span| span.start));
    named.get(twins.count()).copied()
}

/// The nodes of `expression` in its own scope: those of the queries that it holds left out.
pub fn in_scope(expression: &Expression) -> impl Iterator<Item = &Expression> {
    walk_in_scope(expression, false)
}

/// The offset of the first name, a column, a relation or an alias, a CTE's own included,
/// that `query` writes in its own scope; none where it writes none.
pub fn first_name(query: &Expression) -> Option<usize> {
    let names = in_scope(query).filter_map(|node| match node {
        Expression::Cte(cte) => cte.alias.span,
        Expression::Column(column) => column.span.or(column.name.span),
        Expression::Table(table) => table.name.span,
        Expression::Alias(alias) => alias.alias.span,
        _ => None,
    });
    names.map(|span| span.start).min()
}

/// Whether the queries `one` and `other`, of the engine's scopes, are one: equal, an
/// equality that leaves out where names are written, and with the first name of each of
/// their nodes at one place, which tells apart two queries written alike: two CTEs by
/// their names, two set operations by their branches'.
pub fn same(one: &Expression, other: &Expression) -> bool {
    one == other && one.dfs().zip(other.dfs()).all(|(one, other)| first_name(one) == first_name(other))
}
