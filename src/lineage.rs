// SPDX-License-Identifier: EUPL-1.2
//! The lineage of the writes read from scripts: their answers in migration order, the edges
//! of all of them, and the walk over those edges from a column.

use std::collections::{HashMap, HashSet};

use polyglot_sql::TokenType;
use serde_json::{Value, json};

use crate::answer::{Answer, Gap, Refusal, spelled};
use crate::catalog::Catalog;
use crate::dialect::Dialect;
use crate::edge::{Edge, End, Hop};
use crate::format::{Drawing, Format};
use crate::graph::{Graph, Search};
use crate::relation::{Defaults, Name, RelationName, listing, unrepeated};
use crate::script::{Finding, Scripted, Skipped};
use crate::write::Write;

/// Writes of scripts in migration order and their answers; the edges of all these
/// answers, one per pair of ends, of the first kind where several writes give it, each with
/// the ids of those writes; the scripts' findings that bear on a walk, their refused writes,
/// what they do not read, then the relations replaced twice, and their statements skipped; and
/// the catalog as the scripts' declarations give it.
pub struct Lineage<'w> {
    writes: Vec<&'w Write>,
    findings: Vec<&'w Finding>,
    skipped: &'w Skipped,
    pub answers: Vec<Answer>,
    edges: Vec<(Edge, Vec<String>)>,
    declared: Catalog,
    dialect: Dialect,
}

/// An edge that a walk follows, with the ids of its writes and the depth of its first reaching.
type Followed<'l> = (&'l Edge, &'l [String], usize);

/// A walk over the lineage from a column, `from`, a relation's or a step's: each edge that
/// it follows; the cycles among the columns that it meets; and what may hide an edge: the gaps
/// and the refusals of the writes that it meets, each with its write's id, the findings of the
/// scripts that bear on it, and their statements skipped. `lineage` walks the whole lineage
/// from every child of its edges, upstream, so that each edge is at depth 1, `from` is `null`,
/// and the gaps, the refusal and the findings of every write are listed.
pub struct Walk<'l> {
    pub from: Value,
    pub edges: Vec<Followed<'l>>,
    pub gaps: Vec<(&'l str, &'l Gap)>,
    pub refusals: Vec<(&'l str, &'l Refusal)>,
    pub findings: Vec<&'l Finding>,
    pub cycles: Vec<Vec<&'l End>>,
    pub skipped: &'l Skipped,
}

/// The way of a walk, `upstream` or not: the columns that it meets, the first one included;
/// their relations, which are on the way; and the write of the step that it is from, if any.
pub struct Way<'l> {
    columns: HashSet<&'l End>,
    relations: HashSet<&'l RelationName>,
    step: Option<&'l Write>,
    upstream: bool,
}

impl<'l> Way<'l> {
    /// The way of a walk that meets `columns`, `upstream` or not, and, from a step of the write
    /// `step`, `first`, the edges that the step gives: their children are met with that write,
    /// without their relation, that write's target, being on the way upstream.
    pub fn of(columns: Vec<&'l End>, first: &[Followed<'l>], step: Option<&'l Write>, upstream: bool) -> Way<'l> {
        let relations = columns.iter().map(|column| &column.relation).collect();
        let columns = columns.into_iter().chain(first.iter().map(|(edge, ..)| &edge.child)).collect();
        Way { columns, relations, step, upstream }
    }

    /// Whether `write` is met: it fills a relation on the way, or, downstream, reads one, or it
    /// is the write of the step that the walk is from.
    pub fn meets(&self, write: &Write) -> bool {
        let followed = if self.upstream { std::slice::from_ref(&write.target) } else { &write.reads };
        followed.iter().any(|relation| self.relations.contains(relation))
            || self.step.is_some_and(|step| step.id == write.id)
    }

    /// Whether `gap`, one of `write`, which the walk meets under `dialect`, may hide an edge of
    /// it: any gap downstream, since the column that it leaves out may be read there; upstream,
    /// a gap on the whole write or on a column that the walk meets.
    pub fn hides(&self, write: &Write, gap: &Gap, dialect: Dialect) -> bool {
        let met = |column: &String| {
            let column = Name::read(column, dialect);
            column.is_ok_and(|column| self.columns.contains(&End { relation: write.target.clone(), column }))
        };
        !self.upstream || gap.column.as_ref().is_none_or(met)
    }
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
            (needed.into_iter().map(|at| &graph.writes[at].write).collect(), catalog.clone());
        let bearing: [fn(&&Finding) -> bool; 3] = [
            |finding| matches!(finding, Finding::Refused { write: true, .. }),
            |finding| matches!(finding, Finding::NotRead { .. }),
            |finding| matches!(finding, Finding::ReplacedTwice { .. }),
        ];
        let findings = bearing.into_iter().flat_map(|bears| graph.findings.iter().filter(bears)).collect();
        let answers = catalog.answers(&writes, dialect, paths);
        let (mut edges, mut found) = (Vec::new(), HashMap::new());
        for (write, answer) in writes.iter().zip(&answers) {
            for edge in &answer.edges {
                let at = *found.entry((edge.parent.clone(), edge.child.clone())).or_insert(edges.len());
                if at == edges.len() {
                    edges.push((edge.clone(), Vec::new()));
                }
                let (known, ids): &mut (Edge, Vec<String>) = &mut edges[at];
                known.kind = known.kind.min(edge.kind);
                ids.push(write.id.clone());
            }
        }
        Lineage { writes, findings, skipped: &graph.skipped, answers, edges, declared, dialect }
    }

    /// The walk from `from`, upstream, from children to parents, or downstream: each column
    /// once, breadth first, each edge at the depth of its first reaching, with what may hide an
    /// edge of it, as [`Lineage::told`] says. From a step's column, the walk takes at depth 1 the
    /// edges that [`Lineage::through`] gives, then goes on from their parents upstream, or their
    /// children downstream. Why not: no declaration, edge's end or answer's output names a
    /// relation's column; or no path has a hop at that column of the step.
    pub fn walk<'l>(&'l self, from: &'l Start, upstream: bool) -> Result<Walk<'l>, String> {
        let (name, step, first, start) = match from {
            Start::Column(end) if !self.knows(end) => return Err(format!("no script knows the column {end}")),
            Start::Column(end) => (json!(end), None, Vec::new(), vec![(end, 0)]),
            Start::Step(write, step, column) => {
                let first = self.through(write, step, column)?;
                let ends = first.iter().map(|(edge, ..)| if upstream { &edge.parent } else { &edge.child });
                let start = unrepeated(ends).map(|end| (end, 1)).collect();
                (json!({"write": write.id, "step": step, "column": column}), Some(*write), first, start)
            }
        };
        let (mut walk, columns) = self.search(name, start, upstream);
        let way = Way::of(columns, &first, step, upstream);
        walk.edges.splice(0..0, first);
        Ok(self.told(walk, &way))
    }

    /// Whether a declaration, an edge or an answer's output names the column `end`.
    pub fn knows(&self, end: &End) -> bool {
        let output = |(write, answer): (&&Write, &Answer)| {
            write.target == end.relation && answer.columns.iter().flatten().any(|column| *column == end.column)
        };
        self.declared.named(&end.relation).is_some_and(|(_, known)| known.contains(&end.column))
            || self.edges.iter().any(|(edge, _)| edge.parent == *end || edge.child == *end)
            || self.writes.iter().zip(&self.answers).any(output)
    }

    /// The edges of `write` whose paths have a hop at `column` of a step named `step`, of each
    /// where several have that name, in its answer's order, each at depth 1; or why there is none, as [`Lineage::no_hop`] says.
    pub fn through<'l>(&'l self, write: &Write, step: &Name, column: &Name) -> Result<Vec<Followed<'l>>, String> {
        let at = self.writes.iter().position(|known| known.id == write.id).expect("a write's id");
        let (answer, ids) = (&self.answers[at], std::slice::from_ref(&self.writes[at].id));
        let hopped =
            |hop: &Hop| answer.steps[hop.step].name.as_ref() == Some(step) && hop.column.as_ref() == Some(column);
        let edges = answer.edges.iter().filter(|edge| edge.paths.iter().flatten().flatten().any(hopped));
        let edges: Vec<_> = edges.map(|edge| (edge, ids, 1)).collect();
        if edges.is_empty() { Err(self.no_hop(at, step, column)) } else { Ok(edges) }
    }

    /// Why no path of the write at `at` has a hop at the column `column` of a step named `step`:
    /// the write refused, with its reason; no such step; the paths of some of its edges unknown,
    /// with their number; else the step lacks the column, or the column reaches no column of the
    /// target.
    pub fn no_hop(&self, at: usize, step: &Name, column: &Name) -> String {
        let answer = &self.answers[at];
        let named = answer.steps.iter().any(|known| known.name.as_ref() == Some(step));
        let unknown = answer.edges.iter().filter(|edge| edge.paths.is_none()).count();
        let why = match (&answer.refusal, named) {
            (Some(refusal), _) => format!("the write is refused, {}", spelled(&refusal.reason)),
            (None, false) => "the write has no such step".to_string(),
            (None, true) if unknown > 0 => format!("the paths of {unknown} of its edges are unknown"),
            (None, true) => "the step lacks the column, or the column reaches no column of the target".to_string(),
        };
        let id = &self.writes[at].id;
        format!("no path of the write {id} has a hop at the column {column} of a step {step}: {why}")
    }

    /// The whole lineage as a walk from every child of its edges, upstream, each edge at depth
    /// 1 and `from` `null`, with every answer's gaps and refusal, each with its write's id, and
    /// every finding that bears on a walk; then whether `fail_on_refusal` holds and the walk
    /// lists a refusal, an answer's or a script's refused write.
    pub fn whole(&self, fail_on_refusal: bool) -> (Walk<'_>, bool) {
        let children = unrepeated(self.edges.iter().map(|(edge, _)| (&edge.child, 0)));
        let (mut walk, _) = self.search(Value::Null, children.collect(), true);
        let answers = self.answers.iter();
        walk.gaps =
            answers.clone().flat_map(|answer| answer.gaps.iter().map(|gap| (answer.write.as_str(), gap))).collect();
        walk.refusals =
            answers.flat_map(|answer| answer.refusal.iter().map(|refusal| (answer.write.as_str(), refusal))).collect();
        walk.findings.clone_from(&self.findings);
        let broken = walk.findings.iter().any(|finding| matches!(finding, Finding::Refused { .. }));
        let refused = fail_on_refusal && (broken || !walk.refusals.is_empty());
        (walk, refused)
    }

    /// The walk named after `from` that goes on from `start`, columns with their depths, as
    /// [`Lineage::walk`] goes, with nothing yet of what may hide an edge; and the columns that it
    /// meets, those of `start` first.
    fn search<'l>(&'l self, from: Value, start: Vec<(&'l End, usize)>, upstream: bool) -> (Walk<'l>, Vec<&'l End>) {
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
        let columns: Vec<&End> = columns.into_iter().map(|(column, _)| column).collect();
        let (_, mut cycles) = Search::components(&reaches);
        cycles.retain(|members| members.len() > 1 || reaches[members[0]].contains(&members[0]));
        let cycles = cycles.into_iter().map(|members| members.into_iter().map(|at| columns[at]).collect()).collect();
        let (gaps, refusals, findings) = (Vec::new(), Vec::new(), Vec::new());
        (Walk { from, edges, gaps, refusals, findings, cycles, skipped: self.skipped }, columns)
    }

    /// `walk`, whose way is `way`, with what may hide an edge of it: the refusal of each write
    /// that it meets, and its gaps that may, as [`Way`] says; each refused write of the scripts
    /// and what they do not read, any of which may read or write a column of it; and each
    /// relation on the way that is replaced twice, as one of its definitions alone holds.
    pub fn told<'l>(&'l self, mut walk: Walk<'l>, way: &Way) -> Walk<'l> {
        for (write, answer) in self.writes.iter().zip(&self.answers).filter(|(write, _)| way.meets(write)) {
            let hiding = answer.gaps.iter().filter(|gap| way.hides(write, gap, self.dialect));
            walk.gaps.extend(hiding.map(|gap| (write.id.as_str(), gap)));
            walk.refusals.extend(answer.refusal.iter().map(|refusal| (write.id.as_str(), refusal)));
        }
        walk.findings.clone_from(&self.findings);
        walk.findings.retain(|finding| match finding {
            Finding::ReplacedTwice { relation, .. } => way.relations.contains(relation),
            _ => true,
        });
        walk
    }
}

/// Where `trace` and `uses` start: a relation's column, or the column of a step of a write,
/// by the write, the step's name and the column's.
pub enum Start<'w> {
    Column(End),
    Step(&'w Write, Name, Name),
}

impl<'w> Start<'w> {
    /// The start that `argument` names under `dialect`: after the last `/` whose part
    /// before it is the id of one of `writes`, `<step>.<column>`; else
    /// `<relation>.<column>`, the relation under `defaults`; its last part the column. Why
    /// not: neither, or defaults that do not read.
    pub fn read(argument: &str, writes: &'w [Scripted], dialect: Dialect, defaults: &Defaults) -> Result<Self, String> {
        let written = argument.rsplit_once('/');
        let mut writes = writes.iter().map(|scripted| &scripted.write);
        let written = written.and_then(|(write, named)| writes.find(|known| known.id == write).zip(Some(named)));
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
/// those of the column or step that the walk is from, a keyword's with its count, and `value`,
/// a cycle's list or the count of statements skipped.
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
    "/keyword",
    "/count",
    "/value",
];

impl Walk<'_> {
    /// The walk in `format`: drawn, as [`Walk::drawing`] draws it; as JSON, or as JSON
    /// Lines or CSV by [`Format::rendered`] under its headings; or as text, its
    /// [`Walk::lines`].
    pub fn printed(&self, format: Format) -> String {
        if let Some(marks) = format.marks() {
            return self.drawing().printed(&marks);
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
            let mut value = json!({
                "column": self.from,
                "edges": edges.collect::<Vec<_>>(),
                "gaps": gaps.collect::<Vec<_>>(),
                "refusals": refusals.chain(self.found("refused")).collect::<Vec<_>>(),
                "not_read": self.found("not_read"),
                "replaced_twice": self.found("replaced_twice"),
                "cycles": self.cycles,
            });
            self.skipped.fields().into_iter().for_each(|(name, field)| value[name] = field);
            return format.rendered(value, HEADINGS);
        }
        self.lines().join("\n")
    }

    /// The drawing of the walk's text: each edge an arrow from its parent's node to its child's,
    /// labeled with its kind and marked by it, each other line a note.
    pub fn drawing(&self) -> Drawing<'_> {
        let mut drawing = Drawing::default();
        for (at, line) in self.lines().into_iter().enumerate() {
            match self.edges.get(at) {
                Some(&(edge, ..)) => {
                    let ends = [&edge.parent, &edge.child].map(|end| (&end.relation, Some(&end.column)));
                    // The arrows of `Marks` are in the order of the kinds.
                    drawing.arrow(ends, spelled(&edge.kind), edge.kind as usize);
                }
                None => drawing.note(line),
            }
        }
        drawing
    }

    /// The findings of `kind` as JSON, each as `graph` gives it, less its kind.
    pub fn found(&self, kind: &str) -> Vec<Value> {
        let found = self.findings.iter().filter_map(|finding| {
            let mut value = json!(finding);
            (value.as_object_mut()?.remove("kind")? == kind).then_some(value)
        });
        found.collect()
    }

    /// The lines of the walk's text: one per edge, indented by two spaces for each depth after
    /// the first, with the ids of its writes; then one per gap, per refusal of the writes met,
    /// per finding, and per cycle, after its kind and a colon; then [`Skipped::lines`].
    pub fn lines(&self) -> Vec<String> {
        let edges = self
            .edges
            .iter()
            .map(|(edge, writes, depth)| format!("{}{edge} {}", "  ".repeat(depth - 1), listing(*writes)));
        let gaps = self.gaps.iter().map(|(write, gap)| format!("gap: {write} {gap}"));
        let refusals =
            self.refusals.iter().map(|(write, refusal)| format!("refused: {write} {}", spelled(&refusal.reason)));
        let findings = self.findings.iter().map(ToString::to_string);
        let cycles = self.cycles.iter().map(|cycle| format!("cycle: {}", listing(cycle)));
        edges.chain(gaps).chain(refusals).chain(findings).chain(cycles).chain(self.skipped.lines()).collect()
    }
}
