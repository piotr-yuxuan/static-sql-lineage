// SPDX-License-Identifier: EUPL-1.2
//! How a walk over the lineage of scripts prints.

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::{Value, json};

use crate::answer::{Gap, Kind};
use crate::format::{Drawing, Line, Part, Printed};
use crate::lineage::{Joined, Walk};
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
/// with its depth.
#[derive(Default)]
pub struct Sorted<'l> {
    values: Vec<(usize, &'l Met<'l>)>,
    rows: Vec<&'l Met<'l>>,
    behind: Vec<(usize, &'l Met<'l>)>,
}

impl<'l> Sorted<'l> {
    /// The edges of `walk`, which goes `upstream` or not, the nearest first.
    pub fn of(walk: &'l Walk<'l, Kind, Hiding<'l>>, upstream: bool) -> Sorted<'l> {
        let (away, mut sorted) = (Sorted::away(walk, upstream), Sorted::default());
        for (edge, depth) in &walk.edges {
            match away.get(edge.ends(upstream).0) {
                Some(_) if edge.kind == Kind::Rows => sorted.rows.push(edge),
                Some(away) => sorted.values.push((away + 1, edge)),
                None => sorted.behind.push((*depth, edge)),
            }
        }
        sorted.values.sort_by_key(|(away, _)| *away);
        sorted
    }

    /// Each column that the first edges of `walk` leave, or that edges which bear values join to one,
    /// with the fewest such edges between the two.
    pub fn away(walk: &'l Walk<'l, Kind, Hiding<'l>>, upstream: bool) -> HashMap<&'l End, usize> {
        let first = walk.edges.iter().filter(|(_, depth)| *depth == 1).map(|(edge, _)| (edge.ends(upstream).0, 0));
        let mut next: VecDeque<(&End, usize)> = first.collect();
        let bearing = walk.edges.iter().map(|(edge, _)| *edge).filter(|edge| edge.kind != Kind::Rows);
        let bearing = grouped(bearing, |edge| edge.ends(upstream).0);
        let bearing: HashMap<&End, Vec<&Met>> = bearing.into_iter().collect();
        let mut away = HashMap::new();
        while let Some((column, distance)) = next.pop_front() {
            if away.insert(column, distance).is_none() {
                let edges = bearing.get(column).into_iter().flatten();
                next.extend(edges.map(|edge| (edge.ends(upstream).1, distance + 1)));
            }
        }
        away
    }
}

impl Followed<'_> {
    /// The parts that tell the walk's edges from `start`: where it starts; the edges that bear a value;
    /// the rows that they decide or that decide them; and what this leaves out, behind these rows alone
    /// or further than the walk goes.
    pub fn followed(&self, start: &Start) -> Vec<Part> {
        let sorted = Sorted::of(&self.walk, self.upstream);
        let mut opening = vec![self.opening(start)];
        if sorted.values.is_empty() {
            let none = ["its value is known to reach nothing", "no value is known to reach it"];
            opening.push(Line::from(none[usize::from(self.upstream)].to_string()));
        }
        let (edges, further) = &self.walk.further;
        let line = || Line::from(format!("further on, {edges} more edges (--depth)"));
        let named = further.iter().map(|relation| self.names.short(relation));
        let further = (*edges > 0).then(|| line().with(", which bring in ", named));
        let left = self.behind(&sorted).into_iter().chain(further).collect();
        let (values, rows) = (self.pairs(&sorted.values), self.rows(&sorted.rows));
        let parts = [(opening, "writes"), (values, "pairs"), (rows, "relations"), (left, "pairs")];
        parts.into_iter().map(|(lines, noun)| Part { lines, noun }).collect()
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
    /// distance, the pair in the direction of the walk, then the columns copied and those derived.
    pub fn pairs(&self, edges: &[(usize, &Met)]) -> Vec<Line> {
        let pairs = grouped(edges, |(away, edge)| (*away, &edge.child.relation, &edge.parent.relation)).into_iter();
        let lines = pairs.map(|((away, child, parent), edges)| {
            let (child, parent) = (self.names.short(child), self.names.short(parent));
            let pair = if self.upstream { format!("{child} <- {parent}") } else { format!("{parent} -> {child}") };
            let edges: Vec<&Met> = edges.into_iter().map(|(_, edge)| *edge).collect();
            self.derived(self.copied(Line::from(format!("{away} {pair}:")), &edges), &edges)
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

    /// A line for each relation whose rows `edges` decide, with the columns that do, by relation.
    pub fn rows(&self, edges: &[&Met]) -> Vec<Line> {
        let line = |(child, edges): (&RelationName, Vec<&&Met>)| {
            let parents = unrepeated(edges.into_iter().map(|edge| edge.parent));
            let line = Line::from(format!("rows of {} by", self.names.short(child)));
            grouped(parents, |parent| &parent.relation).into_iter().fold(line, |line, (relation, ends)| {
                let label = format!("{}:", self.names.short(relation));
                line.under(&label, ends.into_iter().map(|end| self.names.plain(&end.column)))
            })
        };
        grouped(edges, |edge| &edge.child.relation).into_iter().map(line).collect()
    }

    /// The lines of the edges of `sorted` that lie behind rows alone: with `--all`, as the others are
    /// told; else how many they are, with the relations that only they join.
    pub fn behind(&self, sorted: &Sorted) -> Vec<Line> {
        if sorted.behind.is_empty() {
            return Vec::new();
        }
        if self.all {
            let (rows, values): (Vec<_>, Vec<_>) = sorted.behind.iter().partition(|(_, edge)| edge.kind == Kind::Rows);
            let rows: Vec<&Met> = rows.into_iter().map(|(_, edge)| edge).collect();
            let head = Line::from("behind these rows alone:".to_string());
            return std::iter::once(head).chain(self.pairs(&values)).chain(self.rows(&rows)).collect();
        }
        let told = sorted.values.iter().map(|(_, edge)| *edge).chain(sorted.rows.iter().copied());
        let told: HashSet<&RelationName> = told.flat_map(Met::relations).collect();
        let behind = unrepeated(sorted.behind.iter().flat_map(|(_, edge)| edge.relations()));
        let behind = behind.filter(|relation| !told.contains(relation)).map(|relation| self.names.short(relation));
        let head = format!("behind these rows alone, {} more edges (--all)", sorted.behind.len());
        vec![Line::from(head).with(", which bring in ", behind)]
    }

    /// The part that tells the whole lineage: a line for each relation that writes fill, with how many
    /// edges of each kind come from each other relation.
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

    /// The part that tells the rest of a walk from the whole `relation`: upstream, the steps of the
    /// writes that fill it, and its columns that no edge bearing a value reaches, which the gaps and
    /// the refusals of these writes may hide; downstream, its columns that no edge leaves.
    pub fn described(&self, relation: &RelationName) -> Part {
        let head = match (self.upstream, self.gathered.whole(relation)) {
            (false, _) => "no edge leads on from:",
            (true, Some(true)) => "from no column:",
            (true, Some(false)) => "from no known column:",
            // Of a relation that no write fills, nothing says where its columns come from.
            (true, None) => return Part { lines: Vec::new(), noun: "lines" },
        };
        let mut lines = if self.upstream { self.steps(relation) } else { Vec::new() };
        let apart = self.apart(relation);
        lines.extend((!apart.is_empty()).then(|| Line::from(head.to_string()).with(" ", apart)));
        Part { lines, noun: "lines" }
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
            Line::from(format!("steps{of}:")).with(" ", answered.steps.iter().map(step))
        });
        lines.collect()
    }

    /// The columns of `relation`, which the walk is from, that no edge of it joins, or, upstream, none
    /// that bears a value.
    pub fn apart(&self, relation: &RelationName) -> Vec<String> {
        let edges = self.walk.edges.iter().map(|(edge, _)| *edge);
        let edges = edges.filter(|edge| !self.upstream || edge.kind != Kind::Rows);
        let ends = edges.map(|edge| edge.ends(self.upstream).0).filter(|end| end.relation == *relation);
        let joined: HashSet<&Name> = ends.map(|end| &end.column).collect();
        let apart = self.gathered.columns(relation).filter(|column| !joined.contains(column));
        apart.map(|column| self.names.plain(column)).collect()
    }

    /// The parts that tell what may hide an edge of the walk: its gaps, its refusals, its findings and
    /// its cycles; and the statements skipped.
    pub fn hidden(&self) -> Vec<Part> {
        let (mut refusals, mut findings) = (Vec::new(), Vec::new());
        for hiding in &self.walk.hiding {
            match hiding {
                Hiding::Gap(..) => {}
                Hiding::Refusal(id, refusal) => refusals.push(Line::from(format!("refused: {id} {}", refusal.reason))),
                Hiding::PathsUnknown(id, count) => refusals.push(Line::from(format!("paths_unknown: {id} {count}"))),
                Hiding::Finding(finding) => findings.push(Line::of_finding(finding, self.names)),
            }
        }
        let cycle =
            |ends: &Vec<&End>| Line::from("cycle:".to_string()).with(" ", ends.iter().map(|end| self.names.end(end)));
        let cycles = self.walk.cycles.iter().map(cycle).collect();
        let skipped = self.graph.skipped.lines().into_iter().map(Line::from).collect();
        let parts = [
            (self.gaps(), "gaps"),
            (refusals, "refusals"),
            (findings, "findings"),
            (cycles, "cycles"),
            (skipped, "lines"),
        ];
        parts.into_iter().map(|(lines, noun)| Part { lines, noun }).collect()
    }

    /// The gaps that may hide an edge of the walk, a line for those of one reason and relation, with
    /// the writes that have them.
    pub fn gaps(&self) -> Vec<Line> {
        let gaps = self.walk.hiding.iter().filter_map(|hiding| match hiding {
            Hiding::Gap(id, gap) => Some((*id, *gap)),
            _ => None,
        });
        let alone = Graph::alone(&self.graph.writes).into_iter();
        let alone: HashMap<&str, &RelationName> = alone.map(|(target, write)| (write.id.as_str(), target)).collect();
        let gaps = grouped(gaps, |(_, gap)| (gap.reason, gap.relation.as_deref())).into_iter();
        let lines = gaps.map(|((reason, relation), gaps)| {
            let of = relation.map(|relation| format!(" {}", self.names.shortened(relation))).unwrap_or_default();
            let writes = grouped(gaps, |(id, _)| *id);
            let one = writes.len() == 1;
            let writes = writes.into_iter().map(|(id, gaps)| self.gapped(id, alone.get(id).copied(), &gaps, one));
            Line::from(format!("gap: {}{of} in", spelled(&reason))).with(" ", writes)
        });
        lines.collect()
    }

    /// The write `id`, by its target where it is `alone` in filling it, with the columns that `gaps`,
    /// its own of one reason and relation, are of: their names where there is `one` such write or one
    /// column, else their number.
    pub fn gapped(&self, id: &str, alone: Option<&RelationName>, gaps: &[(&str, &Gap)], one: bool) -> String {
        let write = alone.map_or_else(|| id.to_string(), |target| self.names.short(target));
        let columns = unrepeated(gaps.iter().filter_map(|(_, gap)| gap.column.as_ref()));
        let columns: Vec<String> = columns.map(|column| self.names.plain(column)).collect();
        match columns.len() {
            0 => write,
            count if count > 1 && !one => format!("{write} ({count} columns)"),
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
    /// tells them, and of a relation what [`Followed::described`] does; the whole lineage as
    /// [`Followed::whole`] does; then, for each, what [`Followed::hidden`] tells.
    fn parts(&self) -> Vec<Part> {
        let edges = self.from.map_or_else(|| vec![self.whole()], |start| self.followed(start));
        let described = match self.from {
            Some(Start::Relation { relation }) => Some(self.described(relation)),
            _ => None,
        };
        edges.into_iter().chain(described).chain(self.hidden()).collect()
    }

    /// The column, relation or step that the walk is from, `null` for the whole lineage; its edges,
    /// its gaps, its refusals, its findings, each kind under its name; its cycles; from a step, its
    /// write's edges of unknown paths; from a relation, the writes that fill it, with their answers;
    /// up to a depth, the relations further on; and the fields of [`Skipped::told_in`].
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
            value["further"] = json!(self.walk.further.1);
        }
        self.graph.skipped.told_in(value)
    }

    /// The walk drawn: each edge an arrow from its parent's node to its child's, labeled with its kind
    /// and marked by it; and each line of what [`Followed::hidden`] tells a note.
    fn drawing(&self) -> Drawing<'_> {
        let mut drawing = Drawing::default();
        for (edge, _) in &self.walk.edges {
            let ends = [edge.parent, edge.child].map(|end| (&end.relation, Some(&end.column)));
            // The arrows are in the order of the kinds.
            drawing.arrow(ends, spelled(&edge.kind), edge.kind as usize);
        }
        Part::fitted(&self.hidden(), None).into_iter().for_each(|line| drawing.note(line));
        drawing
    }
}
