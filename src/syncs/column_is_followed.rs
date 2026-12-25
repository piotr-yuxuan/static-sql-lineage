// SPDX-License-Identifier: EUPL-1.2
//! A column is followed: the edges of the answers to the writes of scripts are given to Lineage,
//! with what may hide one, and a walk begins where the caller says.

use serde::Serialize;

use crate::answer::{Gap, Kind, Refusal};
use crate::catalog::Catalog;
use crate::engine::grammar::Grammar;
use crate::engine::known::Known;
use crate::lineage::{Filling, Hides, Joined, Lineage, Origin};
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};
use crate::shared::text::listing;
use crate::syncs::write_is_answered::Answered;
use crate::write::{Finding, Graph, Scripted, Write};

/// Writes of scripts in migration order, each with its answer; what the scripts' reading and their
/// order find; and the catalog as the scripts' declarations give it.
pub struct Gathered<'w> {
    writes: Vec<&'w Write>,
    pub answers: Vec<Answered>,
    findings: &'w [Finding],
    declared: Catalog,
}

/// What may hide an edge of a lineage: a gap or the refusal of a write, with the write's id; the
/// number of the edges of a write whose paths are unknown, any of which may go through the step that
/// a walk is from; or a finding of the scripts.
pub enum Hiding<'a> {
    Gap(&'a str, &'a Gap),
    Refusal(&'a str, &'a Refusal),
    PathsUnknown(&'a str, usize),
    Finding(&'a Finding),
}

impl<'a> Hiding<'a> {
    /// Those of `findings` that may hide an edge, each with the walks that it bears on: the refused
    /// statements, then what the scripts do not read, any of which may read or write any column;
    /// then the relations replaced twice, as one of the definitions of each alone holds.
    pub fn of_findings(findings: &'a [Finding]) -> impl Iterator<Item = (Hides<'a>, Hiding<'a>)> {
        let hides = |finding: &'a Finding| match finding {
            Finding::Refused { .. } => Some((0, Hides::Every)),
            Finding::NotRead { .. } => Some((1, Hides::Every)),
            Finding::ReplacedTwice { relation, .. } => Some((2, Hides::Relation(relation))),
            Finding::DeclaredTwice { .. } | Finding::Cycle { .. } => None,
        };
        let mut found: Vec<_> = findings.iter().filter_map(|finding| Some((hides(finding)?, finding))).collect();
        found.sort_by_key(|((rank, _), _)| *rank);
        found.into_iter().map(|((_, hides), finding)| (hides, Hiding::Finding(finding)))
    }
}

impl<'w> Gathered<'w> {
    /// The writes of `graph` that `from` gives by index and every write that one of them depends
    /// on, transitively, in migration order, each answered with its text and the defaults in force
    /// at its statement against `catalog`, as the scripts' declarations give it and the writes
    /// before it change it, under `dialect`, `full` or not, as [`Answered::of`] says.
    pub fn of(
        graph: &'w Graph,
        from: impl IntoIterator<Item = usize>,
        mut catalog: Catalog,
        dialect: &dyn Grammar,
        full: bool,
    ) -> Gathered<'w> {
        let needed = Graph::transitive(&graph.writes, from, true);
        let writes: Vec<&Write> = needed.into_iter().map(|at| &graph.writes[at].write).collect();
        let declared = catalog.clone();
        let answers = Answered::all(&writes, &mut catalog, dialect, full);
        Gathered { writes, answers, findings: &graph.findings, declared }
    }

    /// The lineage of these writes: the edges of their answers; and what may hide an edge, the gaps
    /// and the refusal of each answer, then the findings that [`Hiding::of_findings`] gives.
    pub fn lineage(&self) -> Lineage<'_, Kind, Hiding<'_>> {
        let filling = |write: &&'w Write| Filling { id: &write.id, target: &write.target, reads: &write.reads };
        let mut lineage = Lineage::of(self.writes.iter().map(filling).collect());
        for (at, Answered { write, answer, .. }) in self.answers.iter().enumerate() {
            answer.edges.iter().for_each(|edge| lineage.join(at, (&edge.parent, &edge.child), edge.kind));
            for gap in &answer.gaps {
                lineage.hide(Hides::Write(at, gap.column.as_ref()), Hiding::Gap(write, gap));
            }
            if let Some(refusal) = &answer.refusal {
                lineage.hide(Hides::Write(at, None), Hiding::Refusal(write, refusal));
            }
        }
        for (hides, finding) in Hiding::of_findings(self.findings) {
            lineage.hide(hides, finding);
        }
        lineage
    }

    /// Where a walk over `lineage`, that of these writes, begins from `start`; or why it does not:
    /// no declaration, edge's end or answer's output names a relation's column, with the writes that
    /// leave the columns of that relation unknown; or no path has a hop at that column of the step.
    /// `lineage` is given what a step's edges leave out, those whose paths are unknown.
    pub fn origin<'a>(
        &'a self,
        start: &'a Start,
        lineage: &mut Lineage<'a, Kind, Hiding<'a>>,
    ) -> Result<Origin<'a, Kind>, String> {
        match start {
            Start::Column(end) if lineage.joins(end) || self.knows(end) => Ok(Origin::Column(end)),
            Start::Column(end) => Err(format!("no script knows the column {end}{}", self.untold(&end.relation))),
            Start::Step { write, step, column, .. } => {
                let at = self.writes.iter().position(|known| known.id == *write).expect("a write's id");
                let (joined, unknown) = (self.through(at, step, column)?, self.answers[at].answer.unrouted());
                if unknown > 0 {
                    lineage.hide(Hides::Write(at, None), Hiding::PathsUnknown(write, unknown));
                }
                Ok(Origin::Step(at, joined))
            }
        }
    }

    /// What says that the columns of `relation` are unknown, with the ids of the writes that leave
    /// them so; nothing where none does.
    pub fn untold(&self, relation: &RelationName) -> String {
        let writes = self.writes.iter().zip(&self.answers);
        let untold = writes.filter(|(write, told)| write.target == *relation && told.answer.columns.is_none());
        let untold = listing(untold.map(|(write, _)| &write.id));
        if untold.is_empty() { untold } else { format!("; the columns of {relation} are unknown: {untold}") }
    }

    /// Whether a declaration or an answer's output names the column `end`.
    pub fn knows(&self, end: &End) -> bool {
        let output = |(write, answered): (&&Write, &Answered)| {
            write.target == end.relation && answered.answer.columns.iter().flatten().any(|column| *column == end.column)
        };
        self.declared.named(&end.relation).is_some_and(|(_, known)| known.contains(&end.column))
            || self.writes.iter().zip(&self.answers).any(output)
    }

    /// The edges of the write at `at` whose paths have a hop at `column` of a step named `step`, of
    /// each where several have that name, in its answer's order; or why there is none, as
    /// [`Gathered::no_hop`] says.
    pub fn through(&self, at: usize, step: &Name, column: &Name) -> Result<Vec<Joined<'_, Kind>>, String> {
        let Answered { write, steps, answer, .. } = &self.answers[at];
        let named = (0..steps.len()).filter(|&at| steps[at].name.as_ref() == Some(step)).collect::<Vec<_>>();
        let edges = answer.through(&named, column).map(|edge| Joined {
            parent: &edge.parent,
            child: &edge.child,
            kind: edge.kind,
            writes: vec![write.as_str()],
        });
        let edges: Vec<_> = edges.collect();
        if edges.is_empty() { Err(self.no_hop(at, !named.is_empty(), step, column)) } else { Ok(edges) }
    }

    /// Why no path of the write at `at` has a hop at the column `column` of a step named `step`,
    /// `named` where it has such a step: the write refused, with its reason; no such step; the
    /// paths of some of its edges unknown, with their number; else the step lacks the column, or
    /// the column reaches no column of the target.
    pub fn no_hop(&self, at: usize, named: bool, step: &Name, column: &Name) -> String {
        let Answered { write, answer, .. } = &self.answers[at];
        let unknown = answer.unrouted();
        let why = match (&answer.refusal, named) {
            (Some(refusal), _) => format!("the write is refused, {}", refusal.reason),
            (None, false) => "the write has no such step".to_string(),
            (None, true) if unknown > 0 => format!("the paths of {unknown} of its edges are unknown"),
            (None, true) => "the step lacks the column, or the column reaches no column of the target".to_string(),
        };
        format!("no path of the write {write} has a hop at the column {column} of a step {step}: {why}")
    }
}

/// Where `trace` and `uses` start: a relation's column, or the column of a step of a write, by the
/// write's id, with its target, the step's name and the column's.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Start<'w> {
    Column(End),
    Step {
        write: &'w str,
        #[serde(skip)]
        target: &'w RelationName,
        step: Name,
        column: Name,
    },
}

impl<'w> Start<'w> {
    /// The start that `argument` names under `dialect`: after the last `/` whose part
    /// before it is the id of one of `writes`, `<step>.<column>`; else
    /// `<relation>.<column>`, the relation under `defaults`; its last part the column. Why
    /// not: neither.
    pub fn read(
        argument: &str,
        writes: &'w [Scripted],
        dialect: &dyn Grammar,
        defaults: &[Name],
    ) -> Result<Self, String> {
        let unnamed = || format!("{argument:?} is not <relation>.<column>");
        // The relation or the step is read before the column, so that it is refused first.
        if let Some((Write { id, target, .. }, named)) = Start::write(argument, writes) {
            let (step, column) = dialect.parts(named).ok_or_else(unnamed)?;
            let (step, column) = (dialect.name_spelled(&step)?, dialect.name_spelled(&column)?);
            return Ok(Start::Step { write: id, target, step, column });
        }
        let (relation, column) = dialect.parts(argument).ok_or_else(unnamed)?;
        let relation = dialect.relation_spelled(&relation, defaults)?;
        Ok(Start::Column(End { relation, column: dialect.name_spelled(&column)? }))
    }

    /// The write of `writes` whose id `argument` gives before its last `/`, and what follows it.
    pub fn write<'a>(argument: &'a str, writes: &'w [Scripted]) -> Option<(&'w Write, &'a str)> {
        let (id, named) = argument.rsplit_once('/')?;
        let known = writes.iter().find(|scripted| scripted.write.id == id)?;
        Some((&known.write, named))
    }
}
