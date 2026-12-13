// SPDX-License-Identifier: EUPL-1.2
//! The lineage of the writes read from scripts: their answers in migration order, the edges
//! of all of them, and the walk over those edges from a column.

use std::collections::{HashMap, HashSet};

use polyglot_sql::TokenType;
use serde_json::{Value, json};

use crate::answer::{Answer, Gap, Refusal, spelled};
use crate::catalog::Catalog;
use crate::command::{Drawing, Format};
use crate::dialect::Dialect;
use crate::edge::{Edge, End, Hop};
use crate::graph::{Graph, Search};
use crate::relation::{Defaults, Name, RelationName, listing, unrepeated};
use crate::script::{Finding, Scripted};
use crate::write::Write;

/// Writes of scripts in migration order and their answers; the edges of all these
/// answers, one per pair of ends, of the first kind where several writes give it, each with
/// the ids of those writes; the scripts' refused writes and what they do not read; and the
/// catalog as the scripts' declarations give it.
pub struct Lineage<'w> {
    writes: Vec<&'w Scripted>,
    refused: Vec<&'w Finding>,
    not_read: Vec<&'w Finding>,
    pub answers: Vec<Answer>,
    edges: Vec<(Edge, Vec<String>)>,
    declared: Catalog,
    dialect: Dialect,
}

/// A walk over the lineage from a column, `from`, a relation's or a step's: each edge that
/// it follows, with the ids of its writes and the depth of its first reaching; the gaps and
/// the refusals of the writes that it meets, each with its write's id; the scripts' refused
/// writes and what they do not read, such as dynamic SQL, any of which may read or write
/// the columns that it follows; and the cycles among those columns. `lineage` walks the
/// whole lineage from every child of its edges, upstream, so that each edge is at depth 1,
/// `from` is `null`, and the gaps and the refusal of every write are listed.
pub struct Walk<'l> {
    pub from: Value,
    pub edges: Vec<(&'l Edge, &'l [String], usize)>,
    pub gaps: Vec<(&'l str, &'l Gap)>,
    pub refusals: Vec<(&'l str, &'l Refusal)>,
    pub refused: Vec<&'l Finding>,
    pub not_read: Vec<&'l Finding>,
    pub cycles: Vec<Vec<&'l End>>,
}

impl<'w> Lineage<'w> {
    /// The lineage of the writes of `graph` that `from` gives by index and of every write
    /// that one of them depends on, transitively, in migration order, each answered with its
    /// text and the defaults in force at its statement against `catalog`, as the scripts'
    /// declarations give it and the writes before it change it, under `dialect`, with the
    /// paths of its edges where `paths` says so: these writes, their answers and the edges
    /// of those answers.
    pub fn of(
        graph: &'w Graph,
        from: impl IntoIterator<Item = usize>,
        mut catalog: Catalog,
        dialect: Dialect,
        paths: bool,
    ) -> Lineage<'w> {
        let needed = Graph::transitive(&graph.writes, from, true);
        let (writes, declared): (Vec<_>, _) =
            (needed.into_iter().map(|at| &graph.writes[at]).collect(), catalog.clone());
        let refused = graph.findings.iter().filter(|finding| matches!(finding, Finding::Refused { write: true, .. }));
        let not_read = graph.findings.iter().filter(|finding| matches!(finding, Finding::NotRead { .. }));
        let asked: Vec<_> = (writes.iter())
            .map(|scripted| {
                let (id, target, sql) = (scripted.id.clone(), scripted.target.to_string(), scripted.text.clone());
                (Write { id, target, sql, paths }, scripted.target.clone(), scripted.defaults.as_slice())
            })
            .collect();
        let answers = catalog.answers(&asked, &Graph::dependencies(writes.iter().copied()).0, dialect);
        let (mut edges, mut found) = (Vec::new(), HashMap::new());
        for (scripted, answer) in writes.iter().zip(&answers) {
            for edge in &answer.edges {
                let at = *found.entry((edge.parent.clone(), edge.child.clone())).or_insert(edges.len());
                if at == edges.len() {
                    edges.push((edge.clone(), Vec::new()));
                }
                let (known, ids): &mut (Edge, Vec<String>) = &mut edges[at];
                known.kind = known.kind.min(edge.kind);
                ids.push(scripted.id.clone());
            }
        }
        let (refused, not_read) = (refused.collect(), not_read.collect());
        Lineage { writes, refused, not_read, answers, edges, declared, dialect }
    }

    /// The walk from `from`, upstream, from children to parents, or downstream: each column
    /// once, breadth first, each edge at the depth of its first reaching. A write is met at a
    /// column of its target upstream, or of a relation that it reads downstream, and gives
    /// its refusal and its gaps on the whole write or on a column of its target that the walk
    /// follows. From a step's column, the walk takes at depth 1 the edges of its write whose
    /// paths have a hop at that column, in its answer's order, then goes on from their
    /// parents upstream, or their children downstream. Why not: no declaration, edge's end or
    /// answer's output names a relation's column; or no path has a hop at that column of the
    /// step, and why, as [`Lineage::no_hop`] says.
    pub fn walk<'l>(&'l self, from: &'l Start, upstream: bool) -> Result<Walk<'l>, String> {
        let (write, step, column) = match from {
            Start::Step(write, step, column) => (write, step, column),
            Start::Column(from) => {
                let output = |(write, answer): (&Scripted, &Answer)| {
                    write.target == from.relation
                        && answer.columns.as_ref().is_some_and(|columns| columns.contains(&from.column))
                };
                let declared = self.declared.get(&from.relation).is_some_and(|(_, known)| known.contains(&from.column));
                let ended = self.edges.iter().any(|(edge, _)| edge.parent == *from || edge.child == *from);
                if !(declared || ended || self.writes.iter().copied().zip(&self.answers).any(output)) {
                    return Err(format!("no script knows the column {from}"));
                }
                return Ok(self.search(json!(from), vec![(from, 0)], upstream));
            }
        };
        let at = self.writes.iter().position(|known| known.id == write.id).expect("a write's id");
        let (answer, ids) = (&self.answers[at], std::slice::from_ref(&self.writes[at].id));
        let index = answer.steps.iter().position(|known| known.name.as_ref() == Some(step));
        let hopped = |hop: &Hop| (Some(hop.step), hop.column.as_ref()) == (index, Some(column));
        let edges = answer.edges.iter().filter(|edge| edge.paths.iter().flatten().flatten().any(hopped));
        let edges: Vec<_> = edges.map(|edge| (edge, ids, 1)).collect();
        if edges.is_empty() {
            return Err(self.no_hop(at, index, step, column));
        }
        let start = edges.iter().map(|(edge, ..)| if upstream { &edge.parent } else { &edge.child });
        let start = unrepeated(start).map(|end| (end, 1)).collect();
        let mut walk = self.search(json!({"write": write.id, "step": step, "column": column}), start, upstream);
        walk.edges.splice(0..0, edges);
        Ok(walk)
    }

    /// Why no path of the write at `at` has a hop at the column `column` of its step `step`,
    /// at `index` among its answer's steps if it has one: the write refused, with its reason;
    /// no such step; the paths of some of its edges unknown, with their number; else the step
    /// lacks the column, or the column reaches no column of the target.
    pub fn no_hop(&self, at: usize, index: Option<usize>, step: &Name, column: &Name) -> String {
        let answer = &self.answers[at];
        let unknown = answer.edges.iter().filter(|edge| edge.paths.is_none()).count();
        let why = match (&answer.refusal, index) {
            (Some(refusal), _) => format!("the write is refused, {}", spelled(&refusal.reason)),
            (None, None) => "the write has no such step".to_string(),
            (None, Some(_)) if unknown > 0 => format!("the paths of {unknown} of its edges are unknown"),
            (None, Some(_)) => "the step lacks the column, or the column reaches no column of the target".to_string(),
        };
        let id = &self.writes[at].id;
        format!("no path of the write {id} has a hop at the column {column} of a step {step}: {why}")
    }

    /// The whole lineage as a walk from every child of its edges, upstream, each edge at depth
    /// 1 and `from` `null`, with every answer's gaps and refusal, each with its write's id;
    /// then whether `fail_on_refusal` holds and the walk lists a refusal, an answer's or a
    /// script's refused write.
    pub fn whole(&self, fail_on_refusal: bool) -> (Walk<'_>, bool) {
        let children = unrepeated(self.edges.iter().map(|(edge, _)| (&edge.child, 0)));
        let mut walk = self.search(Value::Null, children.collect(), true);
        let answers = self.answers.iter();
        walk.gaps =
            answers.clone().flat_map(|answer| answer.gaps.iter().map(|gap| (answer.write.as_str(), gap))).collect();
        walk.refusals =
            answers.flat_map(|answer| answer.refusal.iter().map(|refusal| (answer.write.as_str(), refusal))).collect();
        let refused = fail_on_refusal && !(walk.refusals.is_empty() && walk.refused.is_empty());
        (walk, refused)
    }

    /// The walk named after `from` that goes on from `start`, columns with their depths, as
    /// [`Lineage::walk`] goes.
    fn search<'l>(&'l self, from: Value, start: Vec<(&'l End, usize)>, upstream: bool) -> Walk<'l> {
        // Each edge's ends, the one that the walk comes from first.
        let ends = |edge: &'l Edge| if upstream { (&edge.child, &edge.parent) } else { (&edge.parent, &edge.child) };
        let mut next: HashMap<&End, Vec<usize>> = HashMap::new();
        for (at, (edge, _)) in self.edges.iter().enumerate() {
            next.entry(ends(edge).0).or_default().push(at);
        }
        // The columns in the order of their reaching, each with its depth, and the columns
        // that each reaches.
        let mut places: HashMap<&End, usize> =
            start.iter().enumerate().map(|(at, (column, _))| (*column, at)).collect();
        let (mut columns, mut reaches, mut edges) = (start, vec![Vec::new(); places.len()], Vec::new());
        let mut at = 0;
        while let Some(&(column, depth)) = columns.get(at) {
            for &edge in next.get(column).into_iter().flatten() {
                let ((known, ids), reached) = (&self.edges[edge], ends(&self.edges[edge].0).1);
                let place = *places.entry(reached).or_insert(columns.len());
                if place == columns.len() {
                    columns.push((reached, depth + 1));
                    reaches.push(Vec::new());
                }
                reaches[at].push(place);
                edges.push((known, ids.as_slice(), depth + 1));
            }
            at += 1;
        }
        let (_, components) = Search::components(&reaches);
        let cycles =
            components.into_iter().filter(|members| members.len() > 1 || reaches[members[0]].contains(&members[0]));
        let cycles = cycles.map(|members| members.into_iter().map(|at| columns[at].0).collect()).collect();
        let relations: HashSet<&RelationName> = columns.iter().map(|(column, _)| &column.relation).collect();
        let met = |(write, _): &(&Scripted, &Answer)| {
            if upstream {
                relations.contains(&write.target)
            } else {
                write.reads.iter().any(|read| relations.contains(read))
            }
        };
        let (mut gaps, mut refusals) = (Vec::new(), Vec::new());
        for (write, answer) in self.writes.iter().copied().zip(&self.answers).filter(met) {
            let followed = |column: &String| {
                let column = Name::read(column, self.dialect);
                column.is_ok_and(|column| places.contains_key(&End { relation: write.target.clone(), column }))
            };
            let given = answer.gaps.iter().filter(|gap| gap.column.as_ref().is_none_or(followed));
            gaps.extend(given.map(|gap| (write.id.as_str(), gap)));
            refusals.extend(answer.refusal.iter().map(|refusal| (write.id.as_str(), refusal)));
        }
        let (refused, not_read) = (self.refused.clone(), self.not_read.clone());
        Walk { from, edges, gaps, refusals, refused, not_read, cycles }
    }
}

/// Where `trace` and `uses` start: a relation's column, or the column of a step of a write,
/// by the write, the step's name and the column's.
pub enum Start<'w> {
    Column(End),
    Step(&'w Scripted, Name, Name),
}

impl<'w> Start<'w> {
    /// The start that `argument` names under `dialect`: after the last `/` whose part
    /// before it is the id of one of `writes`, `<step>.<column>`; else
    /// `<relation>.<column>`, the relation under `defaults`; its last part the column. Why
    /// not: neither, or defaults that do not read.
    pub fn read(argument: &str, writes: &'w [Scripted], dialect: Dialect, defaults: &Defaults) -> Result<Self, String> {
        let written = argument.rsplit_once('/');
        let written = written.and_then(|(write, named)| writes.iter().find(|known| known.id == write).zip(Some(named)));
        let named = written.map_or(argument, |(_, named)| named);
        let tokens = dialect.tokens(named).unwrap_or_default();
        let dot = tokens.iter().rposition(|token| token.token_type == TokenType::Dot);
        let dot = dot.ok_or_else(|| format!("{argument:?} is not <relation>.<column>"))?;
        let chars: Vec<char> = named.chars().collect();
        let (before, column) = (&chars[..tokens[dot].span.start], &chars[tokens[dot].span.end..]);
        let (before, column) = (before.iter().collect::<String>(), column.iter().collect::<String>());
        // The relation or the step is read before the column, so that it is refused first.
        Ok(match written {
            Some((write, _)) => Start::Step(write, Name::read(&before, dialect)?, Name::read(&column, dialect)?),
            None => {
                let relation = RelationName::read(&before, dialect, &defaults.read(dialect)?)?;
                Start::Column(End { relation, column: Name::read(&column, dialect)? })
            }
        })
    }
}

/// The headings of a walk's CSV after `item`, as the JSON pointers that they read in an
/// item's value: an edge's fields, its ends' within them, a gap's, a refusal's, a finding's,
/// those of the column or step that the walk is from, and `value`, a cycle's list.
const HEADINGS: &[&str] = &[
    "/parent/relation",
    "/parent/column",
    "/child/relation",
    "/child/column",
    "/kind",
    "/writes",
    "/depth",
    "/write",
    "/step",
    "/relation",
    "/column",
    "/reason",
    "/place",
    "/detail",
    "/value",
];

impl Walk<'_> {
    /// The walk in `format`: drawn, as [`Drawing::of_walk`] draws it; as JSON, or as JSON
    /// Lines or CSV by [`Format::rendered`] under its headings; or as text, its
    /// [`Walk::lines`].
    pub fn printed(&self, format: Format) -> String {
        if let Some(marks) = format.marks() {
            return Drawing::of_walk(self).printed(&marks);
        }
        if format != Format::Text {
            let edges = self.edges.iter().map(|(edge, writes, depth)| {
                let (parent, child, kind) = (&edge.parent, &edge.child, edge.kind);
                json!({"parent": parent, "child": child, "kind": kind, "writes": writes, "depth": depth})
            });
            let gaps = self.gaps.iter().map(|(write, gap)| {
                let (reason, relation, column) = (gap.reason, &gap.relation, &gap.column);
                json!({"write": write, "reason": reason, "relation": relation, "column": column})
            });
            let refusals =
                self.refusals.iter().map(|(write, refusal)| json!({"write": write, "reason": refusal.reason}));
            // A finding of the scripts, by its place and its detail.
            let placed = |finding: &&Finding| match finding {
                Finding::Refused { place, detail, .. } | Finding::NotRead { place, detail } => {
                    Some(json!({"place": place, "detail": detail}))
                }
                _ => None,
            };
            let (edges, gaps, refusals): (Vec<_>, Vec<_>, Vec<_>) =
                (edges.collect(), gaps.collect(), refusals.chain(self.refused.iter().filter_map(placed)).collect());
            let not_read: Vec<_> = self.not_read.iter().filter_map(placed).collect();
            let (from, cycles) = (&self.from, &self.cycles);
            let value = json!({
                "column": from, "edges": edges, "gaps": gaps, "refusals": refusals, "not_read": not_read, "cycles": cycles,
            });
            return format.rendered(value, HEADINGS);
        }
        self.lines().join("\n")
    }

    /// The lines of the walk's text: one per edge, indented by two spaces for each depth after
    /// the first, with the ids of its writes; then one per gap, per refusal, of the writes met
    /// then of the scripts, per finding not read, and per cycle, after its kind and a colon.
    pub fn lines(&self) -> Vec<String> {
        let edges = self
            .edges
            .iter()
            .map(|(edge, writes, depth)| format!("{}{edge} {}", "  ".repeat(depth - 1), listing(*writes)));
        let gaps = self.gaps.iter().map(|(write, gap)| format!("gap: {write} {gap}"));
        let refusals =
            self.refusals.iter().map(|(write, refusal)| format!("refused: {write} {}", spelled(&refusal.reason)));
        let refused = self.refused.iter().chain(&self.not_read).map(ToString::to_string);
        let cycles = self.cycles.iter().map(|cycle| format!("cycle: {}", listing(cycle)));
        edges.chain(gaps).chain(refusals).chain(refused).chain(cycles).collect()
    }
}
