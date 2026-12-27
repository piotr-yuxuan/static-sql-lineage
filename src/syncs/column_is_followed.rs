// SPDX-License-Identifier: EUPL-1.2
//! A column is followed: the edges of the answers to the writes of scripts are given to Lineage,
//! with what may hide one, and a walk begins where the caller says.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::answer::{Answer, Gap, Kind, Refusal};
use crate::catalog::Catalog;
use crate::engine::grammar::Grammar;
use crate::engine::known::Known;
use crate::lineage::{Filling, Hides, Joined, Lineage, Origin};
use crate::names::Names;
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};
use crate::shared::text::{briefly, listing, meant, spelled, unrepeated};
use crate::syncs::write_is_answered::Answered;
use crate::write::{Finding, Graph, Mode, Scripted, Write};

/// Writes of scripts in migration order, each with its answer; the graph of all of these scripts' writes, with what
/// their reading and their order find; and the catalog, as the scripts' declarations give it, then as these writes
/// leave it.
pub struct Gathered<'w> {
    writes: Vec<&'w Write>,
    pub answers: Vec<Answered>,
    graph: &'w Graph,
    declared: Catalog,
    catalog: Catalog,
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

/// What nothing in scripts uses, among what their writes fill: the relations that no other write reads; and,
/// of the others, the columns from which no edges lead to one of these relations: those that no write
/// mentions; those that one does; and those of which a gap or a refusal may hide a use.
pub struct Unused<'a> {
    pub relations: Vec<&'a RelationName>,
    pub unnamed: Vec<End>,
    pub named: Vec<End>,
    pub untold: Vec<End>,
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
    /// before it change it, under `dialect`, `full` or not, as [`Answered::of`] says, its places in
    /// the file.
    pub fn of(
        graph: &'w Graph,
        from: impl IntoIterator<Item = usize>,
        mut catalog: Catalog,
        dialect: &dyn Grammar,
        full: bool,
    ) -> Gathered<'w> {
        let needed = Graph::transitive(&graph.writes, from, true);
        let writes: Vec<&Write> = needed.iter().map(|&at| &graph.writes[at].write).collect();
        let declared = catalog.clone();
        let mut answers = Answered::all(&writes, &mut catalog, dialect, full);
        needed.iter().zip(&mut answers).for_each(|(&at, answer)| answer.place_in(&graph.writes[at].position));
        Gathered { writes, answers, graph, declared, catalog }
    }

    /// The lineage of these writes: the edges of their answers, and what they mention; and what may hide an edge, the gaps
    /// and the refusal of each answer, then the findings that [`Hiding::of_findings`] gives.
    pub fn lineage(&self) -> Lineage<'_, Kind, Hiding<'_>> {
        let mut lineage = Lineage::of(self.fillings().collect());
        for (at, Answered { write, answer, .. }) in self.answers.iter().enumerate() {
            answer.edges.iter().for_each(|edge| lineage.join(at, (&edge.parent, &edge.child), edge.kind));
            answer.mentions.iter().for_each(|column| lineage.mention(at, column));
            for gap in &answer.gaps {
                lineage.hide(Hides::Write(at, gap.column.as_ref()), Hiding::Gap(write, gap));
            }
            if let Some(refusal) = &answer.refusal {
                lineage.hide(Hides::Write(at, None), Hiding::Refusal(write, refusal));
            }
        }
        for (hides, finding) in Hiding::of_findings(&self.graph.findings) {
            lineage.hide(hides, finding);
        }
        lineage
    }

    /// These writes as a lineage takes them: the target of one that contributes to it and is refused is among what
    /// it reads, since its list may name columns of it.
    pub fn fillings(&self) -> impl Iterator<Item = Filling<'_>> {
        self.writes.iter().zip(&self.answers).map(|(write, Answered { answer, .. })| {
            let refused = write.mode == Mode::Contribute && answer.refusal.is_some();
            let reads = write.reads.iter().chain(refused.then_some(&write.target)).collect();
            Filling { id: &write.id, target: &write.target, reads, unnamed: write.unnamed }
        })
    }

    /// The relations that a write with a gap or a refusal may read, and use without telling; and whether it may be
    /// any relation.
    pub fn doubting(&self) -> (HashSet<&RelationName>, bool) {
        let answers = self.answers.iter().map(|Answered { answer, .. }| answer);
        let hiding = self.fillings().zip(answers).filter(|(_, told)| told.refusal.is_some() || !told.gaps.is_empty());
        let (mut relations, mut any) = (HashSet::new(), false);
        for (write, _) in hiding {
            any |= write.unnamed;
            relations.extend(write.reads);
        }
        (relations, any)
    }

    /// The relations that a write reads, but for its own target, each with whether a gap or a refusal may hide the
    /// use of a column of it.
    pub fn read(&self) -> HashMap<&RelationName, bool> {
        let others = |write: &&'w Write| write.reads.iter().filter(|relation| **relation != write.target);
        let (doubted, any) = self.doubting();
        let read = self.writes.iter().flat_map(others);
        read.map(|relation| (relation, any || doubted.contains(relation))).collect()
    }

    /// The writes, by their ids, that read `relation` or contribute to it, and so fail once it is dropped.
    pub fn needing(&self, relation: &RelationName) -> Vec<&str> {
        let fills = |write: &Write| write.mode == Mode::Contribute && write.target == *relation;
        let writes = self.writes.iter().filter(|write| write.reads.contains(relation) || fills(write));
        writes.map(|write| &*write.id).collect()
    }

    /// What nothing in the scripts uses, by `lineage`, that of these writes.
    pub fn unused(&self, lineage: &Lineage<Kind, Hiding>) -> Unused<'_> {
        let read = self.read();
        let filled = unrepeated(self.writes.iter().map(|write| &write.target));
        let (others, relations): (Vec<_>, Vec<_>) = filled.partition(|relation| read.contains_key(relation));
        let (doubted, sure): (Vec<_>, Vec<_>) = others.into_iter().partition(|relation| read[relation]);
        let [last, sure, doubted] = [&relations, &sure, &doubted].map(|relations| self.ends(relations));
        let (used, hidden) = (lineage.leading(&last), lineage.leading(&doubted));
        let idle = sure.iter().chain(&doubted).filter(|end| !used.contains(end)).cloned();
        let (untold, told): (Vec<End>, Vec<End>) = idle.partition(|end| hidden.contains(end));
        let (named, unnamed) = told.into_iter().partition(|end| lineage.mentions(end));
        Unused { relations, unnamed, named, untold }
    }

    /// The columns of `relations`, as [`Gathered::columns`] gives those of each.
    pub fn ends(&self, relations: &[&RelationName]) -> Vec<End> {
        relations.iter().flat_map(|relation| End::of_columns(relation, self.columns(relation))).collect()
    }

    /// Where a walk over `lineage`, that of these writes, begins from `start`; or why it does not:
    /// no declaration, edge's end or answer's output names a relation's column, with the writes that
    /// leave the columns of that relation unknown; or no path has a hop at that column of the step.
    /// `lineage` is given what a step's edges leave out, those whose paths are unknown. A relation that
    /// some script names is always a start. A reason gives columns like one unknown, as `names` do.
    pub fn origin<'a>(
        &'a self,
        start: &'a Start,
        lineage: &mut Lineage<'a, Kind, Hiding<'a>>,
        names: &Names,
    ) -> Result<Origin<'a, Kind>, String> {
        match start {
            Start::Column(end) if lineage.joins(end) || self.knows(end) => Ok(Origin::Column(end)),
            Start::Column(end) => Err(self.unknown(end, names)),
            Start::Relation { relation } => Ok(Origin::Relation(relation)),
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

    /// Why a walk does not begin at the column `end`, which no script knows, with those like it.
    pub fn unknown(&self, end: &End, names: &Names) -> String {
        let like = meant(&names.plain(&end.column), self.columns(&end.relation).map(|column| names.plain(column)));
        format!("no script knows the column {end}{}{like}", self.untold(&end.relation))
    }

    /// What says that the columns of `relation` are unknown, with the ids of the writes that leave
    /// them so, or that no script gives them; nothing where they are known.
    pub fn untold(&self, relation: &RelationName) -> String {
        if self.declared.named(relation).is_none() && self.filling(relation).next().is_none() {
            return format!("; the columns of {relation} are unknown: no script declares it or fills it");
        }
        let untold = self.filling(relation).filter(|(_, told)| told.answer.columns.is_none());
        let untold = briefly(untold.map(|(write, _)| &write.id));
        if untold.is_empty() { untold } else { format!("; the columns of {relation} are unknown: {untold}") }
    }

    /// Whether a declaration or an answer's output names the column `end`.
    pub fn knows(&self, end: &End) -> bool {
        let declared = self.declared.named(&end.relation).into_iter().flat_map(|(_, known)| known);
        declared.chain(self.columns(&end.relation)).any(|column| *column == end.column)
    }

    /// The columns of `relation` as the catalog knows them, then those of the answers to the writes that fill it,
    /// where it cannot tell them all, each once.
    pub fn columns<'a>(&'a self, relation: &'a RelationName) -> impl Iterator<Item = &'a Name> {
        let known = self.catalog.named(relation).into_iter().flat_map(|(_, known)| known);
        let outputs = self.filling(relation).flat_map(|(_, answered)| answered.answer.columns.iter().flatten());
        unrepeated(known.chain(outputs))
    }

    /// Whether nothing may hide an edge to the column `end`: the answers to the writes that fill it have no
    /// refusal, and no gap of the whole write nor of that column, no finding bears on its relation, and every statement
    /// is read; none where no write is known to fill it.
    pub fn sure(&self, end: &End) -> Option<bool> {
        let answers = self.filling(&end.relation).map(|(_, answered)| &answered.answer);
        let fills = |answer: &&Answer| answer.columns.as_ref().is_none_or(|columns| columns.contains(&end.column));
        let mut answers = answers.filter(fills).peekable();
        answers.peek()?;
        let hides = |gap: &Gap| gap.column.as_ref().is_none_or(|column| *column == end.column);
        let hidden = answers.any(|answer| answer.refusal.is_some() || answer.gaps.iter().any(hides));
        Some(!hidden && !self.doubted(&end.relation))
    }

    /// Whether a statement of the scripts, which is not read, or a finding of them, may hide an edge to a column of
    /// `relation`.
    pub fn doubted(&self, relation: &RelationName) -> bool {
        let of = |hides| matches!(hides, Hides::Relation(of) if of == relation);
        self.graph.unread() > 0 || Hiding::of_findings(&self.graph.findings).any(|(hides, _)| of(hides))
    }

    /// The writes that fill `relation`, each with its answer.
    pub fn filling<'a>(&'a self, relation: &'a RelationName) -> impl Iterator<Item = (&'a Write, &'a Answered)> {
        let writes = self.writes.iter().zip(&self.answers);
        writes.filter(|(write, _)| write.target == *relation).map(|(write, answered)| (*write, answered))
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

    /// The names of the steps of the write at `at`, for a message.
    pub fn named_steps(&self, at: usize) -> String {
        let named = briefly(unrepeated(self.answers[at].steps.iter().flat_map(|step| &step.name)));
        if named.is_empty() { "none has a name".to_string() } else { format!("those with a name: {named}") }
    }

    /// Why no path of the write at `at` has a hop at the column `column` of a step named `step`,
    /// `named` where it has such a step: the write refused, with its reason; no such step, with those
    /// that it has; the
    /// paths of some of its edges unknown, with their number; else the step lacks the column, or no edge goes
    /// through it, as of a constant, or a gap of the write hides that one does.
    pub fn no_hop(&self, at: usize, named: bool, step: &Name, column: &Name) -> String {
        let Answered { write, answer, .. } = &self.answers[at];
        let unknown = answer.unrouted();
        let why = match (&answer.refusal, named) {
            (Some(refusal), _) => format!("the write is refused, {}", refusal.reason),
            (None, false) => format!("the write has no step of that name; {}", self.named_steps(at)),
            (None, true) if unknown > 0 => format!("the paths of {unknown} of its edges are unknown"),
            (None, true) => {
                let gaps = listing(unrepeated(answer.gaps.iter().map(|gap| gap.reason)).map(|reason| spelled(&reason)));
                let gaps = if gaps.is_empty() { gaps } else { format!(", unless a gap of the write hides it: {gaps}") };
                format!("the step lacks the column, or no edge goes through it, as of a constant or a count{gaps}")
            }
        };
        format!("no path of the write {write} has a hop at the column {column} of a step {step}: {why}")
    }
}

/// Where `trace` and `uses` start: a relation's column; all the columns of a relation; or the column
/// of a step of a write, by the write's id, with its target, the step's name and the column's.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Start<'w> {
    Column(End),
    Relation {
        relation: RelationName,
    },
    Step {
        write: &'w str,
        #[serde(skip)]
        target: &'w RelationName,
        step: Name,
        column: Name,
    },
}

impl<'w> Start<'w> {
    /// The relation that it is, or whose column it is; none for a step.
    pub fn relation(&self) -> Option<&RelationName> {
        match self {
            Start::Column(End { relation, .. }) | Start::Relation { relation } => Some(relation),
            Start::Step { .. } => None,
        }
    }

    /// The start that `argument` names under `dialect`, relations as `names` reads them under
    /// `defaults`: `<write>/<step>.<column>`, the write by its id, or by its target where it alone
    /// fills it; a write's id, for its target; else `<relation>.<column>` or `<relation>`. Why not: none
    /// of these, or both of the last two.
    pub fn read(
        argument: &str,
        writes: &'w [Scripted],
        names: &Names,
        dialect: &dyn Grammar,
        defaults: &[Name],
    ) -> Result<Self, String> {
        let unnamed = || {
            let like = names.meant(argument);
            format!("no script names {argument}, as a relation or as <relation>.<column>{like}")
        };
        if let Some((write, named)) = Start::write(argument, writes, names, defaults) {
            return Start::step(write, named, dialect);
        }
        if let Some(write) = Graph::by_id(writes, argument) {
            return Ok(Start::Relation { relation: write.target.clone() });
        }
        match (Start::column(argument, names, dialect, defaults)?, names.named(argument, defaults)?) {
            (Some(end), None) => Ok(Start::Column(end)),
            (None, Some(relation)) => Ok(Start::Relation { relation }),
            (Some(End { relation: of, .. }), Some(relation)) => {
                Err(format!("{argument} may be a column of {of}, or the relation {relation}: give more of its name"))
            }
            (None, None) => Err(unnamed()),
        }
    }

    /// The step's column that `named`, `<step>.<column>`, gives of `write`; or why it gives none, its
    /// step read before its column.
    pub fn step(Write { id, target, .. }: &'w Write, named: &str, dialect: &dyn Grammar) -> Result<Self, String> {
        let (step, column) = dialect.parts(named).ok_or_else(|| format!("{named:?} is not <step>.<column>"))?;
        let (step, column) = (dialect.name_spelled(&step)?, dialect.name_spelled(&column)?);
        Ok(Start::Step { write: id, target, step, column })
    }

    /// The column that `argument`, `<relation>.<column>`, gives of a relation that the scripts name;
    /// none where they name none so, or an argument of another form.
    pub fn column(
        argument: &str,
        names: &Names,
        dialect: &dyn Grammar,
        defaults: &[Name],
    ) -> Result<Option<End>, String> {
        let Some((relation, column)) = dialect.parts(argument) else { return Ok(None) };
        let Some(relation) = names.named(&relation, defaults)? else { return Ok(None) };
        Ok(Some(End { relation, column: dialect.name_spelled(&column)? }))
    }

    /// The write of `writes` that `argument` gives before its last `/`, by its id or, where it alone
    /// fills it, by its target; and what follows it.
    pub fn write<'a>(
        argument: &'a str,
        writes: &'w [Scripted],
        names: &Names,
        defaults: &[Name],
    ) -> Option<(&'w Write, &'a str)> {
        let (given, named) = argument.rsplit_once('/')?;
        if let Some(write) = Graph::by_id(writes, given) {
            return Some((write, named));
        }
        let relation = names.named(given, defaults).ok()??;
        Graph::alone(writes).get(&relation).map(|write| (*write, named))
    }
}
