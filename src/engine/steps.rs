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

/// The steps that hold a query one in another, from the outermost one to this query: what each is to the query
/// around it, and its index among the queries of the tree; none for the outermost query itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ancestry(Vec<(StepKind, usize)>);

impl Ancestry {
    /// The ancestry of the step of `kind` at `index` in the query of this one.
    pub fn child(&self, kind: StepKind, index: usize) -> Ancestry {
        Ancestry(self.0.iter().copied().chain([(kind, index)]).collect())
    }

    /// The ancestry of the outermost subquery of this one, if any.
    pub fn subquery(&self) -> Option<Ancestry> {
        let at = self.0.iter().position(|(kind, _)| *kind == StepKind::Subquery)?;
        Some(Ancestry(self.0[..=at].to_vec()))
    }
}

/// What a clause of a query is: its words; for one of a join, the index of this join in its query, and for a
/// `WHEN`, its own in its `MERGE`; and whether it is that of a join that holds others in its parentheses, whose
/// conditions stand in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClauseHead {
    pub words: &'static str,
    pub at: Option<usize>,
    pub holds: bool,
}

impl From<&'static str> for ClauseHead {
    /// The clause of `words`, which is none of a join's, nor a `WHEN`.
    fn from(words: &'static str) -> ClauseHead {
        ClauseHead { words, at: None, holds: false }
    }
}

impl ClauseHead {
    /// The clause `words` of the join that this is, its `ON` or its `USING`; this one, which holds the whole
    /// join, where the join stands in the parentheses of another clause.
    pub fn condition(self, words: &'static str) -> ClauseHead {
        ClauseHead { words: if self.at.is_some() && !self.holds { words } else { self.words }, ..self }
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

/// A clause of a query: the ancestry of this query, and what the clause is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct QueryClause {
    pub ancestry: Ancestry,
    pub head: ClauseHead,
}
