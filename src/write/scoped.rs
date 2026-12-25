// SPDX-License-Identifier: EUPL-1.2
//! The scopes of a query, as the engine gives them, each with its place among them.

use std::fmt;

use polyglot_sql::expressions::Expression;
use polyglot_sql::scope::Scope;
use serde::Serialize;

use super::{Step, first_name, query_of};
use crate::dialect::Dialect;
use crate::relation::Name;

/// What a scope is to the scope that holds it. A step's kind is one of them, but a table function's,
/// as protocol 1 spells it.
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
        match query_of(first) {
            Expression::Subquery(subquery) => first_name(&subquery.this),
            query => first_name(query),
        }
    }

    /// Every scope of `root`, the engine's scopes of a query parsed from `sql`.
    pub fn all(root: &'a Scope, sql: &[char], dialect: Dialect) -> Vec<Scoped<'a>> {
        let (mut pending, mut found) =
            (vec![Scoped { path: ScopePath::default(), scope: root, owner: None }], Vec::new());
        while let Some(scoped) = pending.pop() {
            for (kind, _) in ScopeKind::WORDS {
                pending.extend(kind.held(scoped.scope).iter().enumerate().map(|(at, scope)| {
                    let owner = match (kind, &scope.expression) {
                        (ScopeKind::Cte, Expression::Cte(cte)) => Name::of(&cte.alias, sql, dialect),
                        (ScopeKind::DerivedTable, _) => Step::alias(scoped.scope, at, sql, dialect),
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
