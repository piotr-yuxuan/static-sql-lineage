// SPDX-License-Identifier: EUPL-1.2
//! What is said of one write: its output columns, its edges, its gaps and its refusal.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::engine::known::Known;
use crate::engine::query::Queries;
use crate::engine::steps::QueryClause;
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};

mod deciding;
mod edge;
mod mentions;
mod uses;
mod ways;

pub use deciding::Deciding;
pub use edge::{Edge, Hop, Kind, Paths};
pub use uses::{Missed, Use, Used, Uses};
pub use ways::{Reached, Ways};

/// The answer to one query that a write is read into, then to the whole write.
#[derive(Default)]
pub struct Answer {
    /// The output columns, when they are all known and the write is not refused.
    pub columns: Option<Vec<Name>>,
    /// Whether the query is traced: where it did not, a gap or the refusal says why.
    pub traced: bool,
    pub edges: Vec<Edge>,
    /// The clauses that hold a use from which an edge comes, in their order in the write.
    pub clauses: Vec<ClauseReads>,
    /// The columns of relations that the text of the write names, in their order.
    pub mentions: Vec<End>,
    /// Whether the write may mention any other column of its target, since nobody can tell which: that of one that is
    /// refused, or whose target nobody describes, unless it names them all.
    pub may_mention_any: bool,
    pub gaps: Vec<Gap>,
    pub refusal: Option<Refusal>,
}

/// A clause that an answer lists: by its index among those of its write, or, where these lack it, as the walk
/// knows it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClauseAt {
    Placed(usize),
    Unplaced(QueryClause),
}

/// A clause that an answer lists; and the columns of relations that it reads, each the parent of one of its
/// edges.
pub struct ClauseReads {
    pub clause: ClauseAt,
    pub reads: Vec<End>,
}

/// A query whose columns are followed, with what is read of it in its write: the queries
/// that it holds, itself the first, and what these read; the step that each is, by its index among the
/// write's, none where nobody asks for paths; the names of its output columns, or the relation whose
/// `*` leaves them unknown, if any, or why they make the write refused; the write's target, with its
/// columns, where the write does not define them and they are known, and as the statement names it, where
/// the query reads the target's own row, none elsewhere; and the index of the clause of the write that
/// holds a use, none where nobody asks for clauses.
pub struct Question<'q, 't> {
    pub queries: &'q Queries<'t>,
    pub uses: &'q Uses<'q, 't>,
    pub steps: Option<&'q [Option<usize>]>,
    pub outputs: Result<Result<Vec<Name>, Option<String>>, Refusal>,
    pub target: &'q RelationName,
    pub known: Option<&'q [Name]>,
    pub own: Option<&'q RelationName>,
    pub clause: &'q dyn Fn(&QueryClause) -> Option<usize>,
}

/// A place where an edge may be missing, and why.
#[derive(Debug, Serialize)]
pub struct Gap {
    pub reason: GapReason,
    /// The relation it concerns, or the table function that an `unattributed_use` gap names, as
    /// the write's SQL spells it.
    pub relation: Option<String>,
    /// The output column it concerns.
    pub column: Option<Name>,
    detail: Box<str>,
}

impl Gap {
    /// A gap of `reason` that concerns no relation, and the output column `column`, if any.
    pub fn of(reason: GapReason, column: Option<Name>, detail: impl Into<Box<str>>) -> Gap {
        Gap { reason, relation: None, column, detail: detail.into() }
    }

    /// Its reason, its relation, its column as it is spelled, and its detail, by which gaps are
    /// ordered and one is told once.
    fn key(&self) -> (GapReason, Option<String>, Option<String>, Box<str>) {
        (self.reason, self.relation.clone(), self.column.as_ref().map(Name::to_string), self.detail.clone())
    }

    /// The gap of each of `relations` whose columns `catalog` does not know, as nothing gives
    /// them, or as the statements that do differ.
    fn unknown<'a>(
        relations: impl IntoIterator<Item = &'a RelationName>,
        catalog: &dyn Known,
    ) -> impl Iterator<Item = Gap> {
        relations.into_iter().filter(|relation| catalog.get(relation).is_none()).map(|relation| {
            let detail = match catalog.named_by_any(relation) {
                Some(_) => "the statements that give its columns differ",
                None => "unknown to the catalog",
            };
            Gap { relation: Some(relation.to_string()), ..Gap::of(GapReason::UnknownRelation, None, detail) }
        })
    }
}

/// Why an edge may be missing; in the order of their names, by which gaps are ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GapReason {
    AnalysisFailed,
    UnattributedUse,
    UnknownRelation,
    UnresolvedReference,
    Wildcard,
}

/// Why nothing of a write is traced.
#[derive(Clone, Debug, Serialize)]
pub struct Refusal {
    /// The reason, one word, as protocol 1 spells it.
    pub reason: String,
    pub detail: String,
}

impl Question<'_, '_> {
    /// The gaps of the relations that `catalog` does not know, and of the forms that nothing here reads.
    pub fn unread(&self, catalog: &dyn Known) -> Vec<Gap> {
        let forms = self.queries.unknown.iter().chain(&self.uses.unknown);
        let forms =
            forms.map(|form| Gap::of(GapReason::AnalysisFailed, None, format!("the tool does not read {form}")));
        Gap::unknown(self.queries.relations(), catalog).chain(forms).collect()
    }

    /// The gap of a `*` whose columns are unknown, by `relation` if it is one, with those of the functions
    /// that decide the rows, which `rows` reach.
    pub fn starred(&self, relation: Option<String>, rows: &Reached) -> Vec<Gap> {
        let star = Missed::starred(relation).gap(None);
        let unread = self.uses.met(&Reached::new(), rows).1.into_iter().filter(|missed| missed.relation.is_some());
        unread.map(|missed| missed.gap(None)).chain([star]).collect()
    }

    /// The gaps of what the output columns past the first `count`, which fill columns that nobody can name, reach by
    /// `ways`, with `rows`, what their rows reach.
    pub fn nameless(&self, ways: &Ways, rows: &Reached, count: usize) -> Vec<Gap> {
        let past = self.uses.columns[0].iter().skip(count).map(|column| ways.reached(column, false));
        past.flat_map(|values| self.uses.met(&values, rows).1).map(|missed| missed.gap(None)).collect()
    }

    /// The edges to `child`, an output column, from `ends`, those that it reaches, each with its kind, by
    /// `paths`; but for the conditions on the target's own row.
    pub fn edges(&self, ends: Vec<(usize, Kind)>, child: &End, paths: &HashMap<usize, Paths>) -> Vec<Edge> {
        let ends = ends.into_iter().filter(|(end, kind)| *kind != Kind::Rows || !self.own(&self.uses.ends[*end]));
        let edge = |(end, kind): (usize, Kind)| Edge {
            parent: self.uses.ends[end].clone(),
            child: child.clone(),
            kind,
            paths: paths.get(&end).cloned().flatten(),
        };
        ends.map(edge).collect()
    }

    /// The clauses that decide the rows of the queries of `read`, what the rows of the output columns reach by
    /// `ways`, each with what it reads; but for the target's own row.
    pub fn clauses(&self, ways: &Ways, read: &HashSet<Used>) -> Vec<ClauseReads> {
        let mut clauses = ways.clauses(read, self.clause);
        clauses.iter_mut().for_each(|listed| listed.reads.retain(|end| !self.own(end)));
        clauses
    }

    /// Whether `end` is a column of the target's own row, which gives no edge by a condition.
    pub fn own(&self, end: &End) -> bool {
        self.own.is_some_and(|own| *own == end.relation)
    }
}

impl Answer {
    /// The answer to `asked` against `catalog`: its output columns, its edges and its gaps,
    /// with their paths and its clauses where it gives what they need; or why its write is refused.
    pub fn of(asked: &Question, catalog: &dyn Known) -> Result<Answer, Refusal> {
        if let Some(detail) = &asked.uses.refused {
            return Err(Refusal { reason: "invalid".to_string(), detail: detail.clone() });
        }
        let ways = Ways { uses: asked.uses, steps: asked.steps };
        let rows = ways.reached(&[Use::rows(0)], false);
        let (mut gaps, mentions) = (asked.unread(catalog), asked.uses.mentions());
        let outputs = match asked.outputs.clone()? {
            Ok(outputs) => outputs,
            Err(relation) => {
                gaps.extend(asked.starred(relation, &rows));
                return Ok(Answer { mentions, ..Answer::default() }.ended(gaps));
            }
        };
        let (mut edges, mut read) = (Vec::new(), HashSet::new());
        for (index, child) in End::of_columns(asked.target, &outputs).iter().enumerate() {
            let values = ways.reached(&asked.uses.columns[0][index], false);
            let (ends, unknown) = asked.uses.met(&values, &rows);
            edges.extend(asked.edges(ends, child, &ways.paths(index)).into_iter().map(|edge| (Some(index), edge)));
            gaps.extend(unknown.into_iter().map(|missed| missed.gap(Some(&child.column))));
            // A column that the target lacks has a gap, and no edge for a clause to give.
            if asked.known.is_none_or(|known| known.contains(&child.column)) {
                read.extend([&values, &rows].into_iter().flat_map(Ways::by_rows));
            }
        }
        gaps.extend(asked.nameless(&ways, &rows, outputs.len()));
        let clauses = asked.clauses(&ways, &read);
        let (columns, edges) = (Some(outputs), Edge::ordered(edges));
        Ok(Answer { columns, traced: true, edges, clauses, mentions, ..Answer::default() }.ended(gaps))
    }

    /// The answer to a write that is refused: nothing of it is traced.
    pub fn refused(refusal: Refusal) -> Answer {
        Answer { refusal: Some(refusal), may_mention_any: true, ..Answer::default() }
    }

    /// The relation from which a `*` takes the output columns that this answer, to a query that
    /// reads `reads`, leaves unknown, where the list of the target's columns may tell them: the one
    /// that the query reads alone, which `catalog` says that nobody describes; none for a query
    /// whose columns are `mapped` by position.
    pub fn starred<'a>(
        &self,
        mapped: bool,
        reads: &'a [RelationName],
        catalog: &dyn Known,
    ) -> Option<&'a RelationName> {
        match (&self.columns, &self.refusal, mapped, reads) {
            (None, None, false, [relation]) => {
                Some(relation).filter(|relation| catalog.named_by_any(relation).is_none())
            }
            _ => None,
        }
    }

    /// This answer, whose output columns a `*` leaves unknown, with the edges that `listed`, the
    /// list of its target's columns, tells: those of `given`, the answer to the same query where
    /// the relation that [`Answer::starred`] finds has the columns that the `*` takes, if it gives
    /// the list, neither more nor less. The gaps stay, and the output columns are still unknown.
    pub fn by_list(self, listed: &[Name], given: Answer) -> Answer {
        if given.columns.as_deref() != Some(listed) {
            return self;
        }
        Answer { columns: None, gaps: self.gaps, ..given }
    }

    /// The answer to a contribute write, whose target, `target`, its statement names `found`, from
    /// the answers to its queries, each with the index among the write's steps of each of its own:
    /// their edges to `columns`, those of the target that they write, one per pair of columns, of
    /// the first kind, their clauses and their gaps, with one for the target that `catalog` does
    /// not know, and for each column of `named`, those that the statement names, that it lacks. Its
    /// output columns are unknown where the target is.
    pub fn merged(
        answers: Vec<(Answer, Vec<usize>)>,
        (target, found): (&RelationName, &RelationName),
        columns: Vec<Name>,
        named: &[Name],
        catalog: &dyn Known,
    ) -> Answer {
        let lacked = named.iter().filter(|column| !columns.contains(column)).map(|column| {
            Gap::of(GapReason::UnresolvedReference, Some(column.clone()), format!("{found} has no column {column}"))
        });
        let mut gaps: Vec<Gap> = Gap::unknown([found], catalog).chain(lacked).collect();
        let traced = answers.iter().all(|(answer, _)| answer.traced);
        let (ends, mut edges, mut clauses) = (End::of_columns(target, &columns), Vec::new(), Vec::new());
        let mut mentions = End::of_columns(target, named);
        for (mut answer, steps) in answers {
            for hop in answer.edges.iter_mut().flat_map(|edge| edge.paths.iter_mut().flatten().flatten()) {
                hop.step = steps[hop.step];
            }
            edges.extend(answer.edges.into_iter().map(|edge| (ends.iter().position(|end| *end == edge.child), edge)));
            gaps.extend(answer.gaps);
            clauses.extend(answer.clauses);
            mentions.extend(answer.mentions);
        }
        let columns = catalog.get(target).map(|_| columns);
        Answer { columns, traced, edges: Edge::ordered(edges), clauses, mentions, ..Answer::default() }.ended(gaps)
    }

    /// The edges whose paths have a hop at `column` of one of `steps`, by their indices.
    pub fn through(&self, steps: &[usize], column: &Name) -> impl Iterator<Item = &Edge> {
        let hopped = move |hop: &Hop| steps.contains(&hop.step) && hop.column.as_ref() == Some(column);
        self.edges.iter().filter(move |edge| edge.paths.iter().flatten().flatten().any(hopped))
    }

    /// The number of its edges whose paths are not known.
    pub fn unrouted(&self) -> usize {
        self.edges.iter().filter(|edge| edge.paths.is_none()).count()
    }

    /// This answer with `gaps`, in their order, each once, and so its mentions; and its clauses in their order,
    /// each once, with what it reads that one of its edges comes from, ordered as edges' parents are, a clause
    /// that reads nothing so left out.
    fn ended(mut self, mut gaps: Vec<Gap>) -> Answer {
        gaps.sort_by_cached_key(Gap::key);
        gaps.dedup_by_key(|gap| gap.key());
        self.gaps = gaps;
        self.mentions.sort_by_cached_key(End::key);
        self.mentions.dedup();
        self.clauses.sort_by(|one, other| one.clause.cmp(&other.clause));
        let parents: HashSet<&End> = self.edges.iter().map(|edge| &edge.parent).collect();
        let alike = self.clauses.chunk_by(|one, other| one.clause == other.clause).map(|alike| {
            let reads = alike.iter().flat_map(|listed| &listed.reads);
            let mut reads: Vec<End> = reads.filter(|end| parents.contains(end)).cloned().collect();
            reads.sort_by_cached_key(End::key);
            reads.dedup();
            ClauseReads { clause: alike[0].clause.clone(), reads }
        });
        self.clauses = alike.filter(|listed| !listed.reads.is_empty()).collect();
        self
    }
}
