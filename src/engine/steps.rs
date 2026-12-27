// SPDX-License-Identifier: EUPL-1.2
//! The steps of a query, by their kinds and by the way to each; and the clauses of its queries.

use serde::Serialize;

/// What a step is to the query that holds it, as protocol 1 spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Subquery,
    DerivedTable,
    Cte,
    Branch,
}

/// The way from the outermost query to a step: what each step on it is to the query before, and its index
/// among the queries of the tree; none for the outermost query itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct StepPath(Vec<(StepKind, usize)>);

impl StepPath {
    /// The path of the step of `kind` at `index` in the query at this path.
    pub fn child(&self, kind: StepKind, index: usize) -> StepPath {
        StepPath(self.0.iter().copied().chain([(kind, index)]).collect())
    }

    /// The path of the outermost subquery that the path is of or goes through, if any.
    pub fn subquery(&self) -> Option<StepPath> {
        let at = self.0.iter().position(|(kind, _)| *kind == StepKind::Subquery)?;
        Some(StepPath(self.0[..=at].to_vec()))
    }
}

/// What a clause of a query is: its words; and, for one of a join, the index of this join in its query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClauseHead {
    pub words: &'static str,
    pub join: Option<usize>,
}

impl From<&'static str> for ClauseHead {
    /// The clause of `words`, which is none of a join's.
    fn from(words: &'static str) -> ClauseHead {
        ClauseHead { words, join: None }
    }
}

impl ClauseHead {
    /// The clause `words` of the join that this is, its `ON` or its `USING`; this one, which holds the whole
    /// join, where the join stands in the parentheses of another clause.
    pub fn condition(self, words: &'static str) -> ClauseHead {
        ClauseHead { words: if self.join.is_some() { words } else { self.words }, ..self }
    }

    /// The word that opens the clause of the text that holds this one.
    pub fn opening(self) -> &'static str {
        match self.words {
            "LATERAL VIEW" => "FROM",
            "DISTINCT ON" | "TOP" => "SELECT",
            words => words,
        }
    }
}

/// A clause of a query: the path of this query, and what the clause is.
#[derive(Clone, Debug)]
pub struct ClauseUse {
    pub path: StepPath,
    pub head: ClauseHead,
}
