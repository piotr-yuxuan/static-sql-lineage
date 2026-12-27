// SPDX-License-Identifier: EUPL-1.2
//! The graph of the writes read from scripts: what each write depends on, and the
//! migration order.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use serde::Serialize;

use crate::shared::name::RelationName;
use crate::shared::search::Search;
use crate::shared::text::{grouped, unrepeated};
use crate::write::{Finding, Mode, Script, Scripted, Skipped, Write};

/// The writes of scripts in migration order; what their reading and their order find; and
/// the statements skipped.
#[derive(Serialize)]
pub struct Graph {
    pub writes: Vec<Scripted>,
    pub findings: Vec<Finding>,
    #[serde(skip)]
    pub skipped: Skipped,
}

impl Graph {
    /// The graph of `scripts`: their writes in migration order, as [`Graph::order`] gives it, and
    /// their findings. A cycle is reported with its writes and their targets; so is a relation with
    /// more than one replace write, with those writes.
    pub fn of(scripts: Vec<Script>) -> Graph {
        let (mut writes, mut findings, mut skipped) = (Vec::new(), Vec::new(), Skipped::default());
        for script in scripts {
            writes.extend(script.writes);
            findings.extend(script.findings);
            skipped.add(script.skipped);
        }
        writes.iter_mut().enumerate().for_each(|(rank, scripted): (_, &mut Scripted)| scripted.write.rank = rank);
        let written: Vec<&Write> = writes.iter().map(|scripted| &scripted.write).collect();
        let sequence = Graph::order(&Graph::dependencies(&written));
        findings.extend(Graph::cycles(&written, &sequence));
        findings.extend(Graph::replaced_twice(&written));
        let mut slots: Vec<Option<Scripted>> = writes.into_iter().map(Some).collect();
        let order = sequence.into_iter().flatten();
        let writes = order.map(|at| slots[at].take().expect("each write in one component")).collect();
        Graph { writes, findings, skipped }
    }

    /// The cycles of `sequence`, the migration order of `writes`, as [`Graph::order`] gives it,
    /// each with its writes and their targets.
    pub fn cycles(writes: &[&Write], sequence: &[Vec<usize>]) -> Vec<Finding> {
        let cycle = |members: &Vec<usize>| {
            let targets = unrepeated(members.iter().map(|&at| &writes[at].target));
            Finding::Cycle { writes: Graph::ids(writes, members), relations: targets.cloned().collect() }
        };
        sequence.iter().filter(|members| members.len() > 1).map(cycle).collect()
    }

    /// The relations with more than one replace write among `writes`, each with those writes.
    pub fn replaced_twice(writes: &[&Write]) -> Vec<Finding> {
        let mut twice: Vec<Vec<usize>> = Graph::replacing(writes).into_values().collect();
        twice.retain(|replaces| replaces.len() > 1);
        twice.sort_unstable();
        let found = twice.iter().map(|replaces| Finding::ReplacedTwice {
            relation: writes[replaces[0]].target.clone(),
            writes: Graph::ids(writes, replaces),
        });
        found.collect()
    }

    /// The ids of the writes at `members` among `writes`.
    fn ids(writes: &[&Write], members: &[usize]) -> Vec<String> {
        members.iter().map(|&at| writes[at].id.clone()).collect()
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
        let mut replacing: Vec<usize> = (0..writes.len()).filter(|&at| writes[at].mode == Mode::Replace).collect();
        replacing.sort_by_key(|&at| writes[at].rank);
        let mut by_target: HashMap<_, Vec<usize>> = HashMap::new();
        replacing.into_iter().for_each(|at| by_target.entry(&writes[at].target).or_default().push(at));
        by_target
    }

    /// The layers of the writes: the first holds those that depend on no other, and each other one those
    /// that depend on a write of the layer before it and on none after; each in migration order. In a
    /// cycle, a write depends on those before it alone.
    pub fn layers(&self) -> Vec<Vec<&Write>> {
        let writes: Vec<&Write> = self.writes.iter().map(|scripted| &scripted.write).collect();
        let (mut layers, mut found): (Vec<Vec<&Write>>, Vec<usize>) = (Vec::new(), Vec::new());
        for (at, depends) in Graph::dependencies(&writes).into_iter().enumerate() {
            let layer = depends.into_iter().filter(|&on| on < at).map(|on| found[on] + 1).max().unwrap_or(0);
            layers.resize_with(layers.len().max(layer + 1), Vec::new);
            layers[layer].push(writes[at]);
            found.push(layer);
        }
        layers
    }

    /// Keeps those of its writes that `relation` needs, `upstream`, or those to run again once it changes,
    /// those that fill it included: every write that depends on one of them, so that a contribute write
    /// follows the replace writes of its target.
    pub fn keep(&mut self, relation: &RelationName, upstream: bool) {
        let read: Vec<&Write> = self.writes.iter().map(|scripted| &scripted.write).collect();
        let mut next = Graph::dependencies(&read);
        if !upstream {
            let mut dependents = vec![Vec::new(); next.len()];
            next.iter().enumerate().for_each(|(at, needs)| needs.iter().for_each(|&need| dependents[need].push(at)));
            next = dependents;
        }
        let kept = Graph::closed(self.around(relation, upstream), &next);
        let writes = std::mem::take(&mut self.writes).into_iter().enumerate();
        self.writes = writes.filter(|(at, _)| kept.contains(at)).map(|(_, write)| write).collect();
    }

    /// The writes, by index, that a walk from `relation` comes from: those that fill it; and, not
    /// `upstream`, those that may read it and every write that reads what one of them fills, transitively.
    pub fn around(&self, relation: &RelationName, upstream: bool) -> Vec<usize> {
        let fills = |write: &Write| write.target == *relation || !upstream && write.may_read(relation);
        let around = (0..self.writes.len()).filter(|&at| fills(&self.writes[at].write));
        if upstream { around.collect() } else { Graph::transitive(&self.writes, around, false) }
    }

    /// The writes, by index, that a walk from `relation` may meet: those that [`Graph::around`] gives; and,
    /// not `upstream`, those that add to what one of these fills, since they may mention a column of it.
    pub fn met(&self, relation: &RelationName, upstream: bool) -> Vec<usize> {
        let around = self.around(relation, upstream);
        let filled: HashSet<&RelationName> = around.iter().map(|&at| &self.writes[at].write.target).collect();
        let adds = |write: &Write| !upstream && write.mode == Mode::Contribute && filled.contains(&write.target);
        (0..self.writes.len()).filter(|at| around.binary_search(at).is_ok() || adds(&self.writes[*at].write)).collect()
    }

    /// How many statements of the scripts were not read: those refused, those told as not read, and those skipped.
    pub fn unread(&self) -> usize {
        let told = |finding: &&Finding| match finding {
            Finding::Refused { .. } | Finding::NotRead { .. } => true,
            Finding::ReplacedTwice { .. } | Finding::DeclaredTwice { .. } | Finding::Cycle { .. } => false,
        };
        self.findings.iter().filter(told).count() + self.skipped.total()
    }

    /// The write of `writes` whose id is `id`.
    pub fn by_id<'w>(writes: &'w [Scripted], id: &str) -> Option<&'w Write> {
        writes.iter().map(|scripted| &scripted.write).find(|write| write.id == id)
    }

    /// The relations that one write of `writes` alone fills, each with it.
    pub fn alone(writes: &[Scripted]) -> HashMap<&RelationName, &Write> {
        let by_target = grouped(writes.iter().map(|scripted| &scripted.write), |write| &write.target).into_iter();
        by_target.filter(|(_, writes)| writes.len() == 1).map(|(target, writes)| (target, writes[0])).collect()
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
            read.chain(
                writing(&write.target).filter(|&at| write.mode == Mode::Contribute && writes[at].mode == Mode::Replace),
            )
            .collect()
        });
        depends.collect()
    }

    /// The writes that read what each of `writes` fills, each by its index: its own reader too,
    /// where it reads its target.
    pub fn readers(writes: &[&Write]) -> Vec<Vec<usize>> {
        let mut reading: HashMap<&RelationName, Vec<usize>> = HashMap::new();
        for (at, write) in writes.iter().enumerate() {
            write.reads.iter().for_each(|relation| reading.entry(relation).or_default().push(at));
        }
        writes.iter().map(|write| reading.get(&write.target).cloned().unwrap_or_default()).collect()
    }

    /// The writes `from`, by index among `writes`, and, transitively, with `upstream`, every
    /// write that one of them depends on, or, without, every write that reads what one of them
    /// fills; by index, in migration order. Only a set closed upstream, which
    /// holds every write that one of its writes depends on, can be answered alone.
    pub fn transitive(writes: &[Scripted], from: impl IntoIterator<Item = usize>, upstream: bool) -> Vec<usize> {
        let read: Vec<&Write> = writes.iter().map(|scripted| &scripted.write).collect();
        Graph::closed(from, &if upstream { Graph::dependencies(&read) } else { Graph::readers(&read) })
    }

    /// The writes `from` and, transitively, those that `next` gives after each; by index, in order.
    fn closed(from: impl IntoIterator<Item = usize>, next: &[Vec<usize>]) -> Vec<usize> {
        let (mut pending, mut found): (Vec<usize>, _) = (from.into_iter().collect(), vec![false; next.len()]);
        while let Some(at) = pending.pop() {
            if !std::mem::replace(&mut found[at], true) {
                pending.extend(&next[at]);
            }
        }
        (0..next.len()).filter(|&at| found[at]).collect()
    }
}
