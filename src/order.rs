// SPDX-License-Identifier: EUPL-1.2
//! How the graph of the writes of scripts prints, in migration order.

use serde_json::Value;

use crate::format::{Drawing, Line, PLAIN, Part, Printed};
use crate::names::Names;
use crate::write::{Graph, Write};

/// The graph of scripts as `graph` prints it, with the names of their relations.
pub struct Ordered<'l> {
    pub graph: &'l Graph,
    pub names: &'l Names<'l>,
}

impl Ordered<'_> {
    /// The line of `write`: `<id> <target> <- <relation>, ...`.
    pub fn line(&self, write: &Write) -> Line {
        let head = format!("{} {} <-", write.id, self.names.short(&write.target));
        Line::from(head).with(" ", write.reads.iter().map(|read| self.names.short(read)))
    }

    /// The parts that tell what the scripts' reading and their order find, and the statements skipped.
    pub fn found(&self) -> [Part; 2] {
        let findings = self.graph.findings.iter().map(|finding| Line::of_finding(finding, self.names)).collect();
        let skipped = self.graph.skipped.lines().into_iter().map(Line::from).collect();
        [Part { lines: findings, noun: "findings" }, Part { lines: skipped, noun: "lines" }]
    }
}

impl Printed for Ordered<'_> {
    /// The lines of the writes, in migration order; then the parts that [`Ordered::found`] gives.
    fn parts(&self) -> Vec<Part> {
        let lines = self.graph.writes.iter().map(|scripted| self.line(&scripted.write)).collect();
        std::iter::once(Part { lines, noun: "writes" }).chain(self.found()).collect()
    }

    /// The fields of the graph, with those of [`Skipped::told_in`].
    fn json(&self) -> Value {
        self.graph.skipped.told_in(serde_json::to_value(self.graph).expect("a graph serializes"))
    }

    /// The graph drawn: each write that reads relations a plain arrow from each of them to its target,
    /// labeled with its id; each other line of its text a note.
    fn drawing(&self) -> Drawing<'_> {
        let mut drawing = Drawing::default();
        for write in self.graph.writes.iter().map(|scripted| &scripted.write) {
            for read in &write.reads {
                drawing.arrow([(read, None), (&write.target, None)], write.id.clone(), PLAIN);
            }
            if write.reads.is_empty() {
                drawing.note(self.line(write).text(usize::MAX));
            }
        }
        Part::fitted(&self.found(), None).into_iter().for_each(|line| drawing.note(line));
        drawing
    }
}
