// SPDX-License-Identifier: EUPL-1.2
//! The graph of the writes read from scripts: what each write depends on, and the
//! migration order.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use serde::Serialize;
use serde_json::json;

use crate::catalog::Catalog;
use crate::command::{Drawing, Format};
use crate::relation::{RelationName, listing, unrepeated};
use crate::script::{Finding, Script, Scripted};
use crate::write::Write;

/// The writes of scripts in migration order; what their reading and their order find; and
/// the keyword of each statement skipped, in reading order.
#[derive(Serialize)]
pub struct Graph {
    pub writes: Vec<Scripted>,
    pub findings: Vec<Finding>,
    #[serde(skip)]
    pub skipped: Vec<String>,
}

/// The headings of the graph's CSV after `item`, as the JSON pointers that they read in an
/// item's value: a write's fields, a finding's, a keyword's with its count, and `value`,
/// the count of statements skipped.
const HEADINGS: &[&str] = &[
    "/id",
    "/target",
    "/reads",
    "/kind",
    "/place",
    "/detail",
    "/relation",
    "/writes",
    "/relations",
    "/keyword",
    "/count",
    "/value",
];

/// Tarjan's search for the strongly connected components of nodes, such as writes, by
/// `depends`, the nodes that each depends on.
pub struct Search<'a> {
    depends: &'a [Vec<usize>],
    /// Each write's place in the search, none before it is searched, `usize::MAX` once it
    /// is in a component.
    places: Vec<Option<usize>>,
    searched: usize,
    /// The writes searched and in no component yet.
    stack: Vec<usize>,
    /// Each write's component.
    component: Vec<usize>,
    /// The components, each after those that it depends on, its writes in reading order.
    components: Vec<Vec<usize>>,
}

impl Search<'_> {
    /// The strongly connected components of the nodes by `depends`, the nodes that each
    /// depends on: each node's component, and the components, each after those that it
    /// depends on, its nodes in order.
    pub fn components(depends: &[Vec<usize>]) -> (Vec<usize>, Vec<Vec<usize>>) {
        let count = depends.len();
        let (places, component) = (vec![None; count], vec![0; count]);
        let mut search = Search { depends, places, searched: 0, stack: Vec::new(), component, components: Vec::new() };
        for write in 0..count {
            if search.places[write].is_none() {
                search.connect(write);
            }
        }
        (search.component, search.components)
    }

    /// Searches from `write`, closing each component that it finds; the lowest place that
    /// it reaches.
    fn connect(&mut self, write: usize) -> usize {
        let (place, depends) = (self.searched, self.depends);
        self.searched += 1;
        self.places[write] = Some(place);
        self.stack.push(write);
        let mut low = place;
        for &depended in &depends[write] {
            let reached = match self.places[depended] {
                Some(reached) => reached,
                None => self.connect(depended),
            };
            low = low.min(reached);
        }
        if low == place {
            let at = self.stack.iter().rposition(|&other| other == write).expect("a write searched is stacked");
            let mut members = self.stack.split_off(at);
            members.sort_unstable();
            for &member in &members {
                (self.places[member], self.component[member]) = (Some(usize::MAX), self.components.len());
            }
            self.components.push(members);
        }
        low
    }
}

impl Graph {
    /// The graph of `scripts`, their writes in migration order, as [`Graph::order`] gives it, and
    /// the catalog that their declarations give, each declared in reading order by
    /// [`Catalog::declare`], its finding among its script's at its place: a relation declared
    /// again, or one refused by the catalog's rule; and the targets of replace writes that do not
    /// parse recorded by [`Catalog::untold`]. A cycle is reported with its writes and their
    /// targets; so is a relation with more than one replace write, with those writes.
    pub fn of(scripts: Vec<Script>) -> (Graph, Catalog) {
        let (mut writes, mut findings, mut skipped, mut catalog) =
            (Vec::new(), Vec::new(), Vec::new(), Catalog::default());
        for script in scripts {
            let (start, mut found) = (findings.len(), 0);
            findings.extend(script.findings);
            for (place, relation, columns, before) in script.declarations {
                let finding = match catalog.declare(&relation, columns) {
                    Ok(again) => again.then_some(Finding::DeclaredTwice { place, relation }),
                    Err(detail) => Some(Finding::Refused { place, detail, write: false }),
                };
                if let Some(finding) = finding {
                    findings.insert(start + before + found, finding);
                    found += 1;
                }
            }
            catalog.untold(script.untold);
            writes.extend(script.writes);
            skipped.extend(script.skipped);
        }
        writes.iter_mut().enumerate().for_each(|(rank, scripted): (_, &mut Scripted)| scripted.write.rank = rank);
        let written: Vec<&Write> = writes.iter().map(|scripted| &scripted.write).collect();
        let sequence = Graph::order(&Graph::dependencies(&written));
        let ids = |members: &[usize]| members.iter().map(|&at| written[at].id.clone()).collect::<Vec<_>>();
        findings.extend(sequence.iter().filter(|members| members.len() > 1).map(|members| {
            let targets = unrepeated(members.iter().map(|&at| &written[at].target));
            Finding::Cycle { writes: ids(members), relations: targets.cloned().collect() }
        }));
        let mut twice: Vec<Vec<usize>> = Graph::replacing(&written).into_values().collect();
        twice.retain(|replaces| replaces.len() > 1);
        twice.sort_unstable();
        findings.extend(twice.iter().map(|replaces| Finding::ReplacedTwice {
            relation: written[replaces[0]].target.clone(),
            writes: ids(replaces),
        }));
        let mut slots: Vec<Option<Scripted>> = writes.into_iter().map(Some).collect();
        let order = sequence.into_iter().flatten();
        let writes = order.map(|at| slots[at].take().expect("each write in one component")).collect();
        (Graph { writes, findings, skipped }, catalog)
    }

    /// The migration order of writes by `depends`, their dependencies, each by its index: their
    /// strongly connected components, among those whose dependencies are all ordered the one with
    /// the earliest write next, its writes in their order. A component of more than one write is a
    /// cycle.
    pub fn order(depends: &[Vec<usize>]) -> Vec<Vec<usize>> {
        let (component, components) = Search::components(depends);
        // The dependencies of each component on the others, which it waits on.
        let mut waiting = vec![0; components.len()];
        let mut waiters = vec![Vec::new(); components.len()];
        for (at, needs) in depends.iter().enumerate() {
            for &need in needs {
                let (need, waiter) = (component[need], component[at]);
                if need != waiter {
                    waiting[waiter] += 1;
                    waiters[need].push(waiter);
                }
            }
        }
        let mut free: BinaryHeap<Reverse<(usize, usize)>> =
            (0..components.len()).filter(|&at| waiting[at] == 0).map(|at| Reverse((components[at][0], at))).collect();
        let mut sequence = Vec::new();
        while let Some(Reverse((_, at))) = free.pop() {
            for &waiter in &waiters[at] {
                waiting[waiter] -= 1;
                if waiting[waiter] == 0 {
                    free.push(Reverse((components[waiter][0], waiter)));
                }
            }
            sequence.push(components[at].clone());
        }
        sequence
    }

    /// The migration order of writes by `depends`, as [`Graph::order`] gives it, in waves, each a
    /// run of writes of which none depends on one before it in the run.
    pub fn waves(depends: &[Vec<usize>]) -> Vec<Vec<usize>> {
        let mut waves: Vec<Vec<usize>> = Vec::new();
        // The wave of each write that is in one, from 1.
        let mut waved = vec![0; depends.len()];
        for at in Graph::order(depends).concat() {
            if waves.is_empty() || depends[at].iter().any(|&other| waved[other] == waves.len()) {
                waves.push(Vec::new());
            }
            waved[at] = waves.len();
            waves.last_mut().expect("a wave").push(at);
        }
        waves
    }

    /// The replace writes of each relation, each by its index among `writes`, in the order in
    /// which they are given.
    pub fn replacing<'a>(writes: &[&'a Write]) -> HashMap<&'a RelationName, Vec<usize>> {
        let mut replacing: Vec<usize> = (0..writes.len()).filter(|&at| writes[at].replaces).collect();
        replacing.sort_by_key(|&at| writes[at].rank);
        let mut by_target: HashMap<_, Vec<usize>> = HashMap::new();
        replacing.into_iter().for_each(|at| by_target.entry(&writes[at].target).or_default().push(at));
        by_target
    }

    /// The dependencies of `writes`, each by its index: a write depends on every write of each
    /// relation that it reads, other than its own target; and a contribute write on the replace
    /// writes of its target.
    pub fn dependencies(writes: &[&Write]) -> Vec<Vec<usize>> {
        let mut by_target: HashMap<&RelationName, Vec<usize>> = HashMap::new();
        writes.iter().enumerate().for_each(|(at, write)| by_target.entry(&write.target).or_default().push(at));
        let writing = |relation: &RelationName| by_target.get(relation).into_iter().flatten().copied();
        let depends = writes.iter().map(|write| {
            let read = write.reads.iter().filter(|relation| **relation != write.target).flat_map(writing);
            read.chain(writing(&write.target).filter(|&at| !write.replaces && writes[at].replaces)).collect()
        });
        depends.collect()
    }

    /// The writes `from`, by index among `writes`, and every write that one of them depends
    /// on, transitively, with `upstream`, or that depends on one of them, transitively,
    /// without; by index, in migration order. Only a set closed upstream, which
    /// holds every write that one of its writes depends on, can be answered alone.
    pub fn transitive(writes: &[Scripted], from: impl IntoIterator<Item = usize>, upstream: bool) -> Vec<usize> {
        let depends = Graph::dependencies(&writes.iter().map(|scripted| &scripted.write).collect::<Vec<_>>());
        let mut next = vec![Vec::new(); writes.len()];
        for (at, depended) in depends.into_iter().enumerate() {
            if upstream {
                next[at] = depended;
            } else {
                depended.into_iter().for_each(|other| next[other].push(at));
            }
        }
        let (mut pending, mut found): (Vec<usize>, _) = (from.into_iter().collect(), vec![false; writes.len()]);
        while let Some(at) = pending.pop() {
            if !std::mem::replace(&mut found[at], true) {
                pending.extend(&next[at]);
            }
        }
        (0..writes.len()).filter(|&at| found[at]).collect()
    }

    /// The graph in `format`: drawn, as [`Drawing::of_graph`] draws it; as JSON, JSON Lines or
    /// CSV, by [`Format::rendered`] under its headings, its fields in the order of their names,
    /// `skipped` the number of statements skipped and `skipped_by` each keyword with its count,
    /// as [`Graph::counts`] gives them; or as text, its [`Graph::lines`].
    pub fn printed(&self, format: Format) -> String {
        if let Some(marks) = format.marks() {
            return Drawing::of_graph(self).printed(&marks);
        }
        match format {
            Format::Text => self.lines().join("\n"),
            other => {
                let mut value = serde_json::to_value(self).expect("a graph serialises");
                value["skipped"] = json!(self.skipped.len());
                value["skipped_by"] = (self.counts().iter())
                    .map(|(keyword, count)| json!({"keyword": keyword, "count": count}))
                    .collect();
                other.rendered(value, HEADINGS)
            }
        }
    }

    /// The lines of the graph's text: one per write in migration order,
    /// `<id> <target> <- <relation>, ...`; one per finding; then the number of statements
    /// skipped, with the count of each keyword, and, where `SELECT` or `WITH` is among them, a
    /// line on those queries without a target.
    pub fn lines(&self) -> Vec<String> {
        let counts = self.counts();
        let writes = (self.writes.iter()).map(|Scripted { write, .. }| {
            format!("{} {} <- {}", write.id, write.target, listing(&write.reads)).trim_end().to_string()
        });
        let findings = self.findings.iter().map(ToString::to_string);
        let listed = listing(counts.iter().map(|(keyword, count)| format!("{keyword} {count}")));
        let listed = (!counts.is_empty()).then_some(format!(" ({listed})")).unwrap_or_default();
        let skipped = format!("skipped: {}{listed}", self.skipped.len());
        let queries = counts.get("SELECT").unwrap_or(&0) + counts.get("WITH").unwrap_or(&0);
        let advice = format!("queries without a target: {queries}; create view <target> as <query> makes each a write");
        let advice = (queries > 0).then_some(advice);
        writes.chain(findings).chain([skipped]).chain(advice).collect()
    }

    /// The count of each keyword of the statements skipped, the keywords in their byte order.
    fn counts(&self) -> BTreeMap<&str, usize> {
        let mut counts = BTreeMap::<&str, usize>::new();
        for keyword in &self.skipped {
            *counts.entry(keyword.as_str()).or_default() += 1;
        }
        counts
    }
}
