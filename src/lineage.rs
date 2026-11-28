// SPDX-License-Identifier: EUPL-1.2
//! The lineage of the writes read from scripts: their answers in migration order, the edges
//! of all of them, and the walk over those edges from a column.

use std::collections::{HashMap, HashSet};

use polyglot_sql::TokenType;
use serde_json::json;

use crate::answer::{Answer, Gap, Refusal, spelled};
use crate::catalog::Catalog;
use crate::dialect::Dialect;
use crate::edge::{Edge, End};
use crate::graph::{Graph, Search};
use crate::relation::{Defaults, Name, RelationName, listing};
use crate::script::{Finding, Scripted};
use crate::write::Write;

/// The writes of scripts in migration order and their answers; the edges of all the
/// answers, one per pair of ends, of the first kind where several writes give it, each with
/// the ids of those writes; the scripts' refused writes and what they do not read; and the
/// catalog as the scripts' declarations give it.
pub struct Lineage<'w> {
    writes: &'w [Scripted],
    refused: Vec<&'w Finding>,
    not_read: Vec<&'w Finding>,
    pub answers: Vec<Answer>,
    edges: Vec<(Edge, Vec<String>)>,
    declared: Catalog,
    dialect: Dialect,
}

/// A walk over the lineage from a column, `from`, a relation's or a step's: each edge that
/// it follows, with the ids of its writes and the depth of its first reaching; the gaps and the refusals of the writes
/// that it meets, each with its write's id; the scripts' refused writes and what they do not
/// read, such as dynamic SQL, any of which may read or write the columns that it follows;
/// and the cycles among those columns.
pub struct Walk<'l> {
    pub from: &'l Start,
    pub edges: Vec<(&'l Edge, &'l [String], usize)>,
    pub gaps: Vec<(&'l str, &'l Gap)>,
    pub refusals: Vec<(&'l str, &'l Refusal)>,
    pub refused: Vec<&'l Finding>,
    pub not_read: Vec<&'l Finding>,
    pub cycles: Vec<Vec<&'l End>>,
}

impl<'w> Lineage<'w> {
    /// The lineage of the writes of `graph`, in migration order, each answered with its text
    /// and the defaults in force at its statement against `catalog`, as the scripts'
    /// declarations give it and the writes before it change it, under `dialect`, with the
    /// paths of its edges where `paths` says so.
    pub fn of(graph: &'w Graph, mut catalog: Catalog, dialect: Dialect, paths: bool) -> Lineage<'w> {
        let (writes, declared) = (graph.writes.as_slice(), catalog.clone());
        let refused = graph.findings.iter().filter(|finding| matches!(finding, Finding::Refused { write: true, .. }));
        let not_read = graph.findings.iter().filter(|finding| matches!(finding, Finding::NotRead { .. }));
        let (mut answers, mut edges, mut found) = (Vec::new(), Vec::new(), HashMap::new());
        for scripted in writes {
            let (id, target, sql) = (scripted.id.clone(), scripted.target.to_string(), scripted.text.clone());
            let mut answer =
                catalog.answer(&Write { id, target, sql }, scripted.target.clone(), dialect, &scripted.defaults, paths);
            // Each step at its place in the script's file.
            answer.steps.iter_mut().for_each(|step| {
                step.place = scripted.steps.iter().find(|known| known.at == step.at).and_then(|known| known.place);
            });
            for edge in &answer.edges {
                let at = *found.entry((edge.parent.clone(), edge.child.clone())).or_insert(edges.len());
                if at == edges.len() {
                    edges.push((edge.clone(), Vec::new()));
                }
                let (known, ids): &mut (Edge, Vec<String>) = &mut edges[at];
                known.kind = known.kind.min(edge.kind);
                ids.push(scripted.id.clone());
            }
            answers.push(answer);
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
    /// answer's output names a relation's column; the write has no step of that name, or no
    /// path has a hop at that column of it.
    pub fn walk<'l>(&'l self, from: &'l Start, upstream: bool) -> Result<Walk<'l>, String> {
        let (write, step, column) = match from {
            Start::Step(write, step, column) => (write, step, column),
            Start::Column(column) => {
                let output = |(write, answer): (&Scripted, &Answer)| {
                    write.target == column.relation
                        && answer.columns.as_ref().is_some_and(|columns| columns.contains(&column.column))
                };
                let declared =
                    self.declared.get(&column.relation).is_some_and(|(_, known)| known.contains(&column.column));
                let ended = self.edges.iter().any(|(edge, _)| edge.parent == *column || edge.child == *column);
                if !(declared || ended || self.writes.iter().zip(&self.answers).any(output)) {
                    return Err(format!("no script knows the column {column}"));
                }
                return Ok(self.search(from, vec![(column, 0)], Vec::new(), upstream));
            }
        };
        let answer = &self.answers[self.writes.iter().position(|known| known.id == *write).expect("a write's id")];
        let index = answer.steps.iter().position(|known| known.name.as_ref() == Some(step));
        let index = index.ok_or_else(|| format!("the write {write} has no step {step}"))?;
        let hopped = |edge: &&Edge| {
            edge.paths.iter().flatten().flatten().any(|hop| (hop.step, hop.column.as_ref()) == (index, Some(column)))
        };
        let lineage = |edge: &Edge| {
            self.edges.iter().find(|(known, _)| (&known.parent, &known.child) == (&edge.parent, &edge.child))
        };
        let edges: Vec<_> =
            answer.edges.iter().filter(hopped).filter_map(lineage).map(|(edge, ids)| (edge, &ids[..], 1)).collect();
        if edges.is_empty() {
            return Err(format!("no path has a hop at the column {column} of the step {step}"));
        }
        let start = edges.iter().map(|(edge, ..)| (if upstream { &edge.parent } else { &edge.child }, 1)).collect();
        Ok(self.search(from, start, edges, upstream))
    }

    /// The walk named after `from` that goes on from `start`, columns with their depths,
    /// once `edges` are followed, as [`Lineage::walk`] goes.
    fn search<'l>(
        &'l self,
        from: &'l Start,
        start: Vec<(&'l End, usize)>,
        mut edges: Vec<(&'l Edge, &'l [String], usize)>,
        upstream: bool,
    ) -> Walk<'l> {
        // Each edge's ends, the one that the walk comes from first.
        let ends = |edge: &'l Edge| if upstream { (&edge.child, &edge.parent) } else { (&edge.parent, &edge.child) };
        let mut next: HashMap<&End, Vec<usize>> = HashMap::new();
        for (at, (edge, _)) in self.edges.iter().enumerate() {
            next.entry(ends(edge).0).or_default().push(at);
        }
        // The columns in the order of their reaching, each with its depth, and the columns
        // that each reaches.
        let (mut columns, mut places, mut reaches) = (Vec::new(), HashMap::new(), Vec::new());
        for (column, depth) in start {
            places.entry(column).or_insert_with(|| {
                columns.push((column, depth));
                reaches.push(Vec::new());
                columns.len() - 1
            });
        }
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
        for (write, answer) in self.writes.iter().zip(&self.answers).filter(met) {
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
/// by the write's id, the step's name and the column's.
pub enum Start {
    Column(End),
    Step(String, Name, Name),
}

impl Start {
    /// The start that `argument` names under `dialect` and `defaults`: after the last `/`
    /// whose part before it is the id of one of `writes`, `<step>.<column>`; else
    /// `<relation>.<column>`; its last part the column. Why not: neither.
    pub fn read(argument: &str, writes: &[Scripted], dialect: Dialect, defaults: &Defaults) -> Result<Start, String> {
        let mut slashes = argument.match_indices('/').map(|(at, _)| at);
        let slash = slashes.rfind(|at| writes.iter().any(|known| known.id == argument[..*at]));
        let named = slash.map_or(argument, |at| &argument[at + 1..]);
        let tokens = dialect.tokens(named).unwrap_or_default();
        let dot = tokens.iter().rposition(|token| token.token_type == TokenType::Dot);
        let dot = dot.ok_or_else(|| format!("{argument:?} is not <relation>.<column>"))?;
        let chars: Vec<char> = named.chars().collect();
        let (before, column) = (&chars[..tokens[dot].span.start], &chars[tokens[dot].span.end..]);
        let (before, column) =
            (before.iter().collect::<String>(), Name::read(&column.iter().collect::<String>(), dialect)?);
        Ok(match slash {
            Some(at) => Start::Step(argument[..at].to_string(), Name::read(&before, dialect)?, column),
            None => {
                Start::Column(End { relation: RelationName::read(&before, dialect, &defaults.read(dialect)?)?, column })
            }
        })
    }
}

impl Walk<'_> {
    /// The walk as JSON, or as text: one line per edge, indented by two spaces for each depth
    /// after the first, with the ids of its writes; then one line per gap, per refusal, of the
    /// writes met then of the scripts, per finding not read, and per cycle, after its kind and
    /// a colon.
    pub fn printed(&self, json: bool) -> String {
        if json {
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
            let from = match self.from {
                Start::Column(column) => json!(column),
                Start::Step(write, step, column) => json!({"write": write, "step": step, "column": column}),
            };
            let cycles = &self.cycles;
            return json!({
                "column": from, "edges": edges, "gaps": gaps, "refusals": refusals, "not_read": not_read, "cycles": cycles,
            })
            .to_string();
        }
        let edges = self
            .edges
            .iter()
            .map(|(edge, writes, depth)| format!("{}{edge} {}", "  ".repeat(depth - 1), writes.join(", ")));
        let gaps = self.gaps.iter().map(|(write, gap)| format!("gap: {write} {gap}"));
        let refusals =
            self.refusals.iter().map(|(write, refusal)| format!("refused: {write} {}", spelled(&refusal.reason)));
        let refused = self.refused.iter().chain(&self.not_read).map(ToString::to_string);
        let cycles = self.cycles.iter().map(|cycle| format!("cycle: {}", listing(cycle)));
        edges.chain(gaps).chain(refusals).chain(refused).chain(cycles).collect::<Vec<_>>().join("\n")
    }
}
