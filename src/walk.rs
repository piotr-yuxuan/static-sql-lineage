// SPDX-License-Identifier: EUPL-1.2
//! How a walk over the lineage of scripts prints.

use std::collections::hash_map::{Entry, HashMap};
use std::collections::{HashSet, VecDeque};

use serde_json::{Value, json};

use crate::answer::{Gap, GapReason, Kind};
use crate::format::{Drawing, Line, Part, Printed};
use crate::lineage::{Further, Joined, Walk};
use crate::names::Names;
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};
use crate::shared::text::{grouped, listing, spelled, unrepeated};
use crate::syncs::column_is_followed::{Gathered, Hiding, Start};
use crate::write::{Graph, Mode, Step, Write};

/// An edge that a walk follows.
type Met<'l> = Joined<'l, Kind>;

/// A walk as `trace`, `uses` and `lineage` print it: where it is from, none for the whole lineage;
/// whether it goes upstream; the depth at which it stops, if any; whether its text tells all; the
/// walk; the writes that it was made of, with their answers; the graph of the scripts; and the names
/// of their relations.
pub struct Followed<'l> {
    pub from: Option<&'l Start<'l>>,
    pub upstream: bool,
    pub depth: Option<usize>,
    pub all: bool,
    pub walk: Walk<'l, Kind, Hiding<'l>>,
    pub gathered: &'l Gathered<'l>,
    pub graph: &'l Graph,
    pub names: &'l Names<'l>,
}

/// The edges of a walk as its text tells them: those that bear a value, each with how many of them
/// lie between its far end and where the walk is from, itself included; those by which the ends of
/// these have their rows decided, or decide rows; and the others, to which only such rows lead, each
/// with its depth. Then the columns of each relation that any edge reaches, and those among them that
/// each column reaches.
#[derive(Default)]
pub struct Sorted<'l> {
    values: Vec<(usize, &'l Met<'l>)>,
    rows: Vec<&'l Met<'l>>,
    behind: Vec<(usize, &'l Met<'l>)>,
    reached: HashMap<&'l RelationName, HashSet<&'l Name>>,
    reaching: HashMap<(&'l End, &'l RelationName), Vec<&'l Name>>,
}

impl<'l> Sorted<'l> {
    /// The edges of `walk`, which goes `upstream` or not, the nearest first.
    pub fn of(walk: &'l Walk<'l, Kind, Hiding<'l>>, upstream: bool) -> Sorted<'l> {
        let (away, mut sorted) = (Sorted::away(walk, upstream), Sorted::default());
        for (edge, depth) in &walk.edges {
            let (relation, column) = (&edge.child.relation, &edge.child.column);
            sorted.reached.entry(relation).or_default().insert(column);
            sorted.reaching.entry((edge.parent, relation)).or_default().push(column);
            match Sorted::bears(&away, edge, upstream) {
                Some(away) => sorted.values.push((away, edge)),
                None if away.contains_key(edge.ends(upstream).0) => sorted.rows.push(edge),
                None => sorted.behind.push((*depth, edge)),
            }
        }
        sorted.values.sort_by_key(|(away, _)| *away);
        sorted
    }

    /// The columns of `relation` whose rows `parent` decides, or whose value it bears; none where these
    /// are all that the walk reaches.
    pub fn some(&self, parent: &'l End, relation: &'l RelationName) -> Vec<&'l Name> {
        let some = &self.reaching[&(parent, relation)];
        if some.len() == self.reached[relation].len() { Vec::new() } else { some.clone() }
    }

    /// How many edges that bear values lie between where a walk is from and the far end of `edge`, itself
    /// included, `away` being what [`Sorted::away`] gives of it; none where it bears none from there.
    pub fn bears(away: &HashMap<&End, usize>, edge: &Met, upstream: bool) -> Option<usize> {
        away.get(edge.ends(upstream).0).filter(|_| edge.kind != Kind::Rows).map(|away| away + 1)
    }

    /// Each column that the first edges of `walk` leave, or that edges which bear values join to one,
    /// with the fewest such edges between the two; past its depth too, so that it calls no column one that
    /// only rows lead to where a longer way bears its value.
    pub fn away(walk: &'l Walk<'l, Kind, Hiding<'l>>, upstream: bool) -> HashMap<&'l End, usize> {
        let edges = walk.edges.iter().chain(&walk.further.edges);
        let first = edges.clone().filter(|(_, depth)| *depth == 1).map(|(edge, _)| (edge.ends(upstream).0, 0));
        let mut next: VecDeque<(&End, usize)> = first.collect();
        let bearing = edges.map(|(edge, _)| *edge).filter(|edge| edge.kind != Kind::Rows);
        let bearing = grouped(bearing, |edge| edge.ends(upstream).0);
        let bearing: HashMap<&End, Vec<&Met>> = bearing.into_iter().collect();
        let mut away = HashMap::new();
        while let Some((column, distance)) = next.pop_front() {
            if let Entry::Vacant(nearest) = away.entry(column) {
                nearest.insert(distance);
                let edges = bearing.get(column).into_iter().flatten();
                next.extend(edges.map(|edge| (edge.ends(upstream).1, distance + 1)));
            }
        }
        away
    }
}

impl Followed<'_> {
    /// The parts that tell the walk's edges from `start`: where it starts; which writes fail without it, for
    /// one downstream; the edges that bear a value;
    /// the rows that they decide or that decide them; and what this leaves out, behind these rows alone
    /// or further than the walk goes.
    pub fn followed(&self, start: &Start) -> Vec<Part> {
        let sorted = Sorted::of(&self.walk, self.upstream);
        let opening = self.opened(start, &sorted);
        let mut left = if self.all { self.all_behind(&sorted) } else { self.behind(&sorted).into_iter().collect() };
        left.extend(self.further());
        let (values, rows) = (self.pairs(&sorted.values), self.rows(&sorted, &sorted.rows));
        let parts = [(opening, "writes"), (values, "pairs"), (rows, "relations"), (left, "pairs")];
        parts.into_iter().map(|(lines, noun)| Part { lines, noun }).collect()
    }

    /// The lines that open a walk from `start`, whose edges are `sorted`: where it starts; downstream, which
    /// writes fail without it; and that no edge bears a value, where none does.
    pub fn opened(&self, start: &Start, sorted: &Sorted) -> Vec<Line> {
        let ended = self.ended(start).filter(|_| sorted.values.is_empty()).map(|none| Line::from(none.to_string()));
        let alike = start.relation().and_then(|relation| self.names.told_apart(relation));
        let opening = std::iter::once(self.opening(start)).chain(alike);
        opening.chain(self.breaking(start)).chain(ended).collect()
    }

    /// Whether nothing told beside the walk may hide what it lacks: no gap, no refusal, no finding, and no statement
    /// that is skipped.
    pub fn sure(&self) -> bool {
        self.walk.hiding.is_empty() && self.graph.skipped.total() == 0
    }

    /// The columns that a walk from `start`, downstream, meets by its value and that writes mention, each with
    /// whether it is where the walk is from, and with these writes, by their ids.
    pub fn mentioned(&self, start: &Start) -> Vec<(bool, &End, &[&str])> {
        let away = Sorted::away(&self.walk, self.upstream);
        let own = |end: &End| match start {
            Start::Column(from) => end == from,
            Start::Relation { relation } => end.relation == *relation,
            Start::Step { .. } => false,
        };
        let mentions = self.walk.mentions.iter().map(|(end, writes)| (own(end), *end, *writes));
        mentions.filter(|(own, end, _)| *own || away.contains_key(end)).collect()
    }

    /// Adds to `value`, the JSON of a walk downstream from `start`, the writes that mention each column that it
    /// meets by its value and, from a relation, those that need it.
    pub fn needed_in(&self, value: &mut Value, start: &Start) {
        let mentions = self.mentioned(start).into_iter();
        value["mentions"] = mentions.map(|(_, column, writes)| json!({"column": column, "writes": writes})).collect();
        if let Start::Relation { relation } = start {
            value["needed_by"] = json!(self.gathered.needing(relation));
        }
    }

    /// The writes that fail once what the walk is from, `start`, is dropped: those that mention the column, or that
    /// need the relation, as [`Gathered::needing`] gives them; then the others that mention a column that its value reaches; each as a text calls it.
    pub fn failing(&self, start: &Start) -> [Vec<String>; 2] {
        let alone = Graph::alone(&self.graph.writes);
        let (own, others): (Vec<_>, Vec<_>) = self.mentioned(start).into_iter().partition(|(own, ..)| *own);
        let [own, others] = [own, others].map(|mentions| mentions.into_iter().flat_map(|(_, _, writes)| writes));
        let needing = match start {
            Start::Relation { relation } => self.gathered.needing(relation),
            _ => Vec::new(),
        };
        let own: Vec<&str> = unrepeated(needing.into_iter().chain(own.copied())).collect();
        let others: Vec<&str> = unrepeated(others.copied()).filter(|write| !own.contains(write)).collect();
        [own, others].map(|writes| writes.into_iter().map(|id| self.called(id, &alone)).collect())
    }

    /// What a walk downstream from `start` says where no write fails without it: whether there is none, or one may
    /// be hidden; nothing of a step, which fails with its write.
    pub fn unneeded(&self, start: &Start) -> Option<Line> {
        let verb = match start {
            Start::Column(_) => "names",
            Start::Relation { .. } => "reads",
            Start::Step { .. } => return None,
        };
        Some(Line::from(match self.sure() {
            true => format!("no write {verb} it"),
            false => format!("no write found that {verb} it, but what is told below may hide one"),
        }))
    }

    /// The lines of these writes, or what [`Followed::unneeded`] says of none; nothing upstream.
    pub fn breaking(&self, start: &Start) -> Vec<Line> {
        if self.upstream {
            return Vec::new();
        }
        let failing = self.failing(start);
        let none = self.unneeded(start).filter(|_| failing[0].is_empty());
        let heads = ["fail without it", "fail without a column that its value reaches"].into_iter();
        let lines = heads.zip(failing).filter(|(_, writes)| !writes.is_empty());
        let lines = lines.map(|(head, writes)| Line::from(format!("{head} ({}):", writes.len())).with(" ", writes));
        none.into_iter().chain(lines).collect()
    }

    /// What a walk from `start` says where no edge of it bears a value: whether there is none, or one may be
    /// hidden; nothing, upstream, of a column that no write fills, nor of a relation, whose columns
    /// [`Followed::described`] tells.
    pub fn ended(&self, start: &Start) -> Option<&'static str> {
        let known = match start {
            Start::Column(end) if self.upstream => self.gathered.sure(end)?,
            Start::Relation { .. } if self.upstream => return None,
            Start::Step { .. } if self.sure() => {
                return Some(
                    "no edge through it bears a value, as of a constant, or of a column that only decides rows",
                );
            }
            _ => self.sure(),
        };
        let told = [
            [
                "no column found that its value reaches, but what is told below may hide one",
                "its value reaches no column",
            ],
            [
                "no column found that gives it its value, but what is told below may hide one",
                "no column gives it its value, as of a constant or a count",
            ],
        ];
        Some(told[usize::from(self.upstream)][usize::from(known)])
    }

    /// What the walk leaves out as it stops at a depth: how many edges, how many things that may hide
    /// one, and the relations that only these edges join; none where it leaves out nothing.
    pub fn further(&self) -> Option<Line> {
        let Further { edges, hiding, relations } = &self.walk.further;
        let left = [(edges.len(), "edges"), (*hiding, "gaps, refusals or findings")].into_iter();
        let left = left.filter(|(count, _)| *count > 0).map(|(count, noun)| format!("{count} more {noun}"));
        let left = left.collect::<Vec<_>>().join(" and ");
        let relations = relations.iter().map(|relation| self.names.short(relation));
        let line = || Line::from(format!("further on, {left} (--depth)")).with(", which bring in ", relations).aside();
        (!left.is_empty()).then(line)
    }

    /// Where the walk is from, with the writes that fill its relation, those that contribute told.
    pub fn opening(&self, start: &Start) -> Line {
        let (named, relation) = match start {
            Start::Column(end) => (self.names.end(end), &end.relation),
            Start::Relation { relation } => (self.names.short(relation), relation),
            Start::Step { write, step, column, .. } => {
                return Line::from(format!("{write}/{}.{}", self.names.plain(step), self.names.plain(column)));
            }
        };
        let writes = self.gathered.filling(relation).map(|(write, _)| match write.mode {
            Mode::Replace => write.id.clone(),
            Mode::Contribute => format!("{} (contribute)", write.id),
        });
        let mut writes = writes.peekable();
        let none = if writes.peek().is_none() { ", which no write fills" } else { "" };
        Line::from(format!("{named}{none}")).with(", filled by ", writes)
    }

    /// A line for each pair of relations that `edges`, which bear values, join at one distance: the
    /// distance, but for the whole lineage, the pair in the direction of the walk, then the columns
    /// copied and those derived.
    pub fn pairs(&self, edges: &[(usize, &Met)]) -> Vec<Line> {
        let pairs = grouped(edges, |(away, edge)| (*away, &edge.child.relation, &edge.parent.relation)).into_iter();
        let lines = pairs.map(|((away, child, parent), edges)| {
            let (child, parent) = (self.names.short(child), self.names.short(parent));
            let pair = if self.upstream { format!("{child} <- {parent}") } else { format!("{parent} -> {child}") };
            let pair = if self.from.is_some() { format!("{away} {pair}:") } else { format!("{pair}:") };
            let edges: Vec<&Met> = edges.into_iter().map(|(_, edge)| *edge).collect();
            self.derived(self.copied(Line::from(pair), &edges), &edges)
        });
        lines.collect()
    }

    /// `line`, then the columns that `edges` copy, each with its new name where it has one.
    pub fn copied(&self, line: Line, edges: &[&Met]) -> Line {
        let copies = edges.iter().filter(|edge| edge.kind == Kind::Copy);
        let copies = copies.map(|edge| {
            let [parent, child] = [edge.parent, edge.child].map(|end| self.names.plain(&end.column));
            if edge.parent.column == edge.child.column { parent } else { format!("{parent} as {child}") }
        });
        line.under("copy", copies)
    }

    /// `line`, then the columns that `edges` derive, those derived from the same ones together.
    pub fn derived(&self, line: Line, edges: &[&Met]) -> Line {
        let derived = edges.iter().filter(|edge| edge.kind == Kind::Derive);
        let derived = grouped(derived, |edge| &edge.child.column).into_iter();
        let derived =
            derived.map(|(child, edges)| (child, edges.into_iter().map(|edge| &edge.parent.column).collect()));
        let derived: Vec<(&Name, Vec<&Name>)> = derived.collect();
        grouped(&derived, |(_, parents)| parents).into_iter().fold(line, |line, (parents, children)| {
            let line = line.under("derive", children.into_iter().map(|(child, _)| self.names.plain(child)));
            line.with(" from ", parents.iter().map(|parent| self.names.plain(parent)))
        })
    }

    /// The lines of the rows that `edges`, some of `sorted`, decide: for each relation, the columns that
    /// decide those of all its columns that the walk reaches, by relation; then those that decide the
    /// rows of some alone, which they name, as a subquery of one output column does.
    pub fn rows(&self, sorted: &Sorted, edges: &[&Met]) -> Vec<Line> {
        let decided = unrepeated(edges.iter().map(|edge| (&edge.child.relation, edge.parent)));
        let decided = grouped(decided, |(child, _)| *child).into_iter();
        let decided = decided.flat_map(|(child, pairs)| {
            let pairs = grouped(pairs, |(child, parent)| sorted.some(parent, child));
            pairs.into_iter().map(move |(some, pairs)| (child, some, pairs))
        });
        let lines = decided.map(|(child, some, pairs)| {
            let some = listing(some.into_iter().map(|column| self.names.plain(column)));
            let some = if some.is_empty() { some } else { format!(" ({some})") };
            let line = Line::from(format!("rows of {}{some} by", self.names.short(child)));
            self.listed(line, pairs.into_iter().map(|(_, parent)| parent))
        });
        lines.collect()
    }

    /// `line`, then `ends`, by relation.
    pub fn listed<'a>(&self, line: Line, ends: impl Iterator<Item = &'a End>) -> Line {
        grouped(ends, |end| &end.relation).into_iter().fold(line, |line, (relation, ends)| {
            let label = format!("{}:", self.names.short(relation));
            line.under(&label, ends.into_iter().map(|end| self.names.plain(&end.column)))
        })
    }

    /// How many edges of `sorted` lie behind rows alone, with the relations that only they join; none
    /// where there are none.
    pub fn behind(&self, sorted: &Sorted) -> Option<Line> {
        let told = sorted.values.iter().map(|(_, edge)| *edge).chain(sorted.rows.iter().copied());
        let told: HashSet<&RelationName> = told.flat_map(Met::relations).collect();
        let behind = unrepeated(sorted.behind.iter().flat_map(|(_, edge)| edge.relations()));
        let behind = behind.filter(|relation| !told.contains(relation)).map(|relation| self.names.short(relation));
        let head = format!("behind these rows alone, {} more edges (--all)", sorted.behind.len());
        (!sorted.behind.is_empty()).then(|| Line::from(head).with(", which bring in ", behind).aside())
    }

    /// The lines of these edges, as the others are told, but for the rows told with those.
    pub fn all_behind(&self, sorted: &Sorted) -> Vec<Line> {
        let (rows, values): (Vec<_>, Vec<_>) = sorted.behind.iter().partition(|(_, edge)| edge.kind == Kind::Rows);
        let told: HashSet<_> = sorted.rows.iter().map(|edge| (&edge.child.relation, edge.parent)).collect();
        let rows = rows.into_iter().map(|(_, edge)| edge);
        let rows: Vec<&Met> = rows.filter(|edge| !told.contains(&(&edge.child.relation, edge.parent))).collect();
        let head = (!sorted.behind.is_empty()).then(|| Line::from("behind these rows alone:".to_string()));
        head.into_iter().chain(self.pairs(&values)).chain(self.rows(sorted, &rows)).collect()
    }

    /// The part that tells every edge of the whole lineage, as a walk's are told.
    pub fn every(&self) -> Part {
        let sorted = Sorted::of(&self.walk, self.upstream);
        let (values, rows) = (self.pairs(&sorted.values), self.rows(&sorted, &sorted.rows));
        Part { lines: values.into_iter().chain(rows).collect(), noun: "pairs" }
    }

    /// The part that tells the whole lineage in numbers: a line for each relation that writes fill, with
    /// how many edges of each kind come from each other one.
    pub fn whole(&self) -> Part {
        let edges = self.walk.edges.iter().map(|(edge, _)| *edge);
        let line = |(child, edges): (&RelationName, Vec<&Met>)| {
            let line = Line::from(format!("{} <-", self.names.short(child)));
            grouped(edges, |edge| &edge.parent.relation).into_iter().fold(line, |line, (parent, edges)| {
                let count = |kind: Kind| (edges.iter().filter(|edge| edge.kind == kind).count(), spelled(&kind));
                let counts = [Kind::Copy, Kind::Derive, Kind::Rows].map(count).into_iter();
                let counts = counts.filter(|(count, _)| *count > 0).map(|(count, kind)| format!("{count} {kind}"));
                line.under(&format!("{}:", self.names.short(parent)), counts)
            })
        };
        Part { lines: grouped(edges, |edge| &edge.child.relation).into_iter().map(line).collect(), noun: "relations" }
    }

    /// The part that tells the rest of a walk: upstream, the steps of the writes that fill the whole relation that it
    /// is from, if it is, then the columns met that no edge bearing a value reaches; downstream, the columns of this
    /// relation that no edge leaves, those that a write mentions first.
    pub fn described(&self) -> Part {
        let relation = if let Some(Start::Relation { relation }) = self.from { Some(relation) } else { None };
        let ends = relation.into_iter().flat_map(|relation| self.apart(relation)).collect::<Vec<_>>();
        let lines = if self.upstream {
            relation.into_iter().flat_map(|relation| self.steps(relation)).chain(self.unsourced(ends)).collect()
        } else {
            self.idle(&ends)
        };
        Part { lines, noun: "lines" }
    }

    /// The lines of `ends`, columns that no edge leaves: those that a write mentions, then the others.
    pub fn idle(&self, ends: &[End]) -> Vec<Line> {
        let named: HashSet<&End> = self.walk.mentions.iter().map(|(end, _)| *end).collect();
        let (named, unnamed): (Vec<_>, Vec<_>) = ends.iter().partition(|end| named.contains(end));
        let heads = match self.sure() {
            true => ["named, but reach no column:", "reach no column, and no write names them:"],
            false => ["named, but no column found that they reach:", "no use found of:"],
        };
        let lines = heads.into_iter().zip([named, unnamed]).filter(|(_, ends)| !ends.is_empty());
        let columns = |ends: Vec<&End>| ends.into_iter().map(|end| self.names.plain(&end.column)).collect::<Vec<_>>();
        lines.map(|(head, ends)| Line::from(head.to_string()).with(" ", columns(ends))).collect()
    }

    /// The lines of the ends that [`Followed::unfed`] gives: those that no column gives its value, as of
    /// a constant or a count, then those for which a gap or a refusal may hide one.
    pub fn unsourced(&self, ends: Vec<End>) -> Vec<Line> {
        let met = self.unfed(&ends).into_iter().filter_map(|end| Some((self.gathered.sure(end)?, end)));
        let (sure, hidden): (Vec<_>, Vec<_>) = met.partition(|(sure, _)| *sure);
        let heads = ["from no column, as a constant or a count:", "no column found that gives a value to:"];
        let lines = heads.into_iter().zip([sure, hidden]).filter(|(_, ends)| !ends.is_empty());
        let lines =
            lines.map(|(head, ends)| self.listed(Line::from(head.to_string()), ends.into_iter().map(|(_, end)| end)));
        lines.collect()
    }

    /// Of `ends`, then of the columns that bear the value upstream, before the walk's depth, those that no
    /// edge bearing a value reaches.
    pub fn unfed<'a>(&'a self, ends: &'a [End]) -> Vec<&'a End> {
        let away = Sorted::away(&self.walk, self.upstream);
        let bears = |edge: &Met| Sorted::bears(&away, edge, self.upstream).is_some();
        let bearing: Vec<_> = self.walk.edges.iter().filter(|(edge, _)| bears(edge)).collect();
        let fed: HashSet<&End> = bearing.iter().map(|(edge, _)| edge.child).collect();
        let before = bearing.iter().filter(|(_, depth)| self.depth.is_none_or(|last| *depth < last));
        let met = ends.iter().chain(before.map(|(edge, _)| edge.parent));
        unrepeated(met.filter(|end| !fed.contains(end))).collect()
    }

    /// A line for each write that fills `relation` and has steps: these, each with its place.
    pub fn steps(&self, relation: &RelationName) -> Vec<Line> {
        let step = |step: &Step| {
            let name = step.name.as_ref().map_or_else(|| spelled(&step.kind), |name| self.names.plain(name));
            format!("{name} {}", spelled(&step.place))
        };
        let one = self.gathered.filling(relation).nth(1).is_none();
        let filling = self.gathered.filling(relation).filter(|(_, answered)| !answered.steps.is_empty());
        let lines = filling.map(|(write, answered)| {
            let of = if one { String::new() } else { format!(" of {}", write.id) };
            Line::from(format!("steps{of}:")).with(" ", answered.steps.iter().map(step)).aside()
        });
        lines.collect()
    }

    /// The columns of `relation`, which the walk is from, that no edge of it joins, or, upstream, none
    /// that bears a value.
    pub fn apart(&self, relation: &RelationName) -> Vec<End> {
        let edges = self.walk.edges.iter().map(|(edge, _)| *edge);
        let edges = edges.filter(|edge| !self.upstream || edge.kind != Kind::Rows);
        let ends = edges.map(|edge| edge.ends(self.upstream).0).filter(|end| end.relation == *relation);
        let joined: HashSet<&Name> = ends.map(|end| &end.column).collect();
        End::of_columns(relation, self.gathered.columns(relation).filter(|column| !joined.contains(column)))
    }

    /// The parts that tell what may hide an edge of the walk: its gaps, its refusals, its findings and
    /// its cycles; and the statements skipped.
    pub fn hidden(&self) -> Vec<Part> {
        let (mut refusals, mut findings) = (Vec::new(), Vec::new());
        for hiding in &self.walk.hiding {
            match hiding {
                Hiding::Gap(..) => {}
                Hiding::Refusal(id, refusal) => refusals.push(Line::from(format!("refused: {id} {}", refusal.reason))),
                Hiding::PathsUnknown(id, count) => {
                    let unknown = format!("paths_unknown: {count} edges of {id} may go through this step too");
                    refusals.push(Line::from(unknown));
                }
                Hiding::Finding(finding) => findings.push(Line::of_finding(finding, self.names)),
            }
        }
        let cycle =
            |ends: &Vec<&End>| Line::from("cycle:".to_string()).with(" ", ends.iter().map(|end| self.names.end(end)));
        let cycles = self.walk.cycles.iter().map(cycle).collect();
        let parts =
            [(self.gaps(), "gaps"), (refusals, "refusals"), (findings, "findings"), (cycles, "cycles")].into_iter();
        parts.map(|(lines, noun)| Part { lines, noun }).chain([Part::of_skipped(&self.graph.skipped)]).collect()
    }

    /// The gaps that may hide an edge of the walk, a line for those of one reason, by relation, as
    /// [`Followed::gapping`] gives them; or, where the text tells all, a line for each relation.
    pub fn gaps(&self) -> Vec<Line> {
        let lines = grouped(self.gapping(), |(reason, of, _)| (*reason, self.all.then(|| of.clone()))).into_iter();
        let lines = lines.map(|((reason, _), gaps)| {
            let head = Line::from(format!("gap: {}", spelled(&reason)));
            gaps.into_iter().fold(head, |line, (_, of, writes)| line.under(&of, writes))
        });
        lines.collect()
    }

    /// These gaps, by their reason and what opens those of one relation, each with the writes that have
    /// them.
    pub fn gapping(&self) -> Vec<(GapReason, String, Vec<String>)> {
        let gaps = self.walk.hiding.iter().filter_map(|hiding| match hiding {
            Hiding::Gap(id, gap) => Some((*id, *gap)),
            _ => None,
        });
        let alone = Graph::alone(&self.graph.writes);
        let gaps = grouped(gaps, |(_, gap)| (gap.reason, gap.relation.as_deref())).into_iter();
        let gaps = gaps.map(|((reason, relation), gaps)| {
            let of = relation.map(|relation| format!("{} ", self.names.shortened(relation))).unwrap_or_default();
            let writes = grouped(gaps, |(id, _)| *id);
            let named = self.all || writes.len() == 1;
            let writes = writes.into_iter().map(|(id, gaps)| self.gapped(self.called(id, &alone), &gaps, named));
            (reason, format!("{of}in"), writes.collect())
        });
        gaps.collect()
    }

    /// The write `id`, by its target where it is among those that `alone` fill theirs.
    pub fn called(&self, id: &str, alone: &HashMap<&RelationName, &Write>) -> String {
        let target = Graph::by_id(&self.graph.writes, id).map(|write| &write.target);
        let target = target.filter(|target| alone.contains_key(target));
        target.map_or_else(|| id.to_string(), |target| self.names.short(target))
    }

    /// `write`, as a text calls it, with the columns that `gaps`, its own of one reason and relation, are
    /// of: their names where they are to be `named` or there is one alone, else their number.
    pub fn gapped(&self, write: String, gaps: &[(&str, &Gap)], named: bool) -> String {
        let columns = unrepeated(gaps.iter().filter_map(|(_, gap)| gap.column.as_ref()));
        let columns: Vec<String> = columns.map(|column| self.names.plain(column)).collect();
        match columns.len() {
            0 => write,
            count if count > 1 && !named => format!("{write} ({count} columns)"),
            _ => format!("{write} ({})", listing(columns)),
        }
    }

    /// The findings of `kind` as JSON, each as `graph` gives it, less its kind.
    pub fn found(&self, kind: &str) -> Vec<Value> {
        let found = self.walk.hiding.iter().filter_map(|hiding| {
            let Hiding::Finding(finding) = hiding else { return None };
            let mut value = json!(finding);
            (value.as_object_mut()?.remove("kind")? == kind).then_some(value)
        });
        found.collect()
    }

    /// The gaps, the refusals of writes and of statements, and the writes of a step whose paths are
    /// unknown, as JSON gives them.
    pub fn unread(&self) -> [Vec<Value>; 3] {
        let [mut gaps, mut refusals, mut unknown] = [const { Vec::new() }; 3];
        for hiding in &self.walk.hiding {
            match hiding {
                Hiding::Gap(write, gap) => {
                    let (reason, relation, column) = (gap.reason, &gap.relation, &gap.column);
                    gaps.push(json!({"write": write, "reason": reason, "relation": relation, "column": column}));
                }
                Hiding::Refusal(write, refusal) => refusals.push(json!({"write": write, "reason": refusal.reason})),
                Hiding::PathsUnknown(write, count) => unknown.push(json!({"write": write, "count": count})),
                Hiding::Finding(_) => {}
            }
        }
        refusals.extend(self.found("refused"));
        [gaps, refusals, unknown]
    }
}

impl Printed for Followed<'_> {
    /// The parts of a walk: from a column, a step or a relation, its edges as [`Followed::followed`]
    /// tells them, then what [`Followed::described`] does; the whole lineage as
    /// [`Followed::every`] does with `--all`, else [`Followed::whole`]; then, for each, what
    /// [`Followed::hidden`] tells.
    fn parts(&self) -> Vec<Part> {
        let edges = match self.from {
            Some(start) => self.followed(start),
            None if self.all => vec![self.every()],
            None => vec![self.whole()],
        };
        let described = self.from.map(|_| self.described());
        edges.into_iter().chain(described).chain(self.hidden()).collect()
    }

    /// The column, relation or step that the walk is from, `null` for the whole lineage, with the other relations that
    /// may be its own; its edges,
    /// its gaps, its refusals, its findings, each kind under its name; its cycles; from a step, its
    /// write's edges of unknown paths; from a relation, the writes that fill it, with their answers;
    /// up to a depth, what it leaves out; and the fields of [`Skipped::told_in`].
    fn json(&self) -> Value {
        let edges = self.walk.edges.iter().map(|(edge, depth)| {
            let (parent, child, kind, writes) = (edge.parent, edge.child, edge.kind, &edge.writes);
            json!({"parent": parent, "child": child, "kind": kind, "writes": writes, "depth": depth})
        });
        let [gaps, refusals, unknown] = self.unread();
        let mut value = json!({
            "column": self.from,
            "edges": edges.collect::<Vec<_>>(),
            "gaps": gaps,
            "refusals": refusals,
            "not_read": self.found("not_read"),
            "replaced_twice": self.found("replaced_twice"),
            "cycles": self.walk.cycles,
        });
        if let Some(start) = self.from.filter(|_| !self.upstream) {
            self.needed_in(&mut value, start);
        }
        if let Some(relation) = self.from.and_then(Start::relation) {
            value["told_apart"] = json!(self.names.alike(relation));
        }
        match self.from {
            Some(Start::Step { .. }) => value["paths_unknown"] = json!(unknown),
            Some(Start::Relation { relation }) => {
                let writes = self.gathered.filling(relation).map(|(Write { id, target, mode, .. }, answer)| {
                    json!({"id": id, "target": target, "mode": spelled(mode), "answer": answer})
                });
                value["writes"] = writes.collect();
            }
            _ => {}
        }
        if self.depth.is_some() {
            let Further { edges, hiding, relations } = &self.walk.further;
            value["further"] = json!({"edges": edges.len(), "hiding": hiding, "relations": relations});
        }
        self.graph.skipped.told_in(value)
    }

    /// The walk drawn: each edge an arrow from its parent's node to its child's, labeled with its kind
    /// and marked by it; and each other line of its text a note.
    fn drawing(&self) -> Drawing<'_> {
        let mut drawing = Drawing::default();
        for (edge, _) in &self.walk.edges {
            let ends = [edge.parent, edge.child].map(|end| (&end.relation, Some(&end.column)));
            // The arrows are in the order of the kinds.
            drawing.arrow(ends, spelled(&edge.kind), edge.kind as usize);
        }
        if let Some(start) = self.from {
            let mut opening = self.opened(start, &Sorted::of(&self.walk, self.upstream));
            opening.extend(self.further());
            drawing.notes(&[Part { lines: opening, noun: "lines" }, self.described()]);
        }
        drawing.notes(&self.hidden());
        drawing
    }
}
