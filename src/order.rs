// SPDX-License-Identifier: EUPL-1.2
//! How the graph of the writes of scripts prints, in migration order.

use serde_json::Value;

use crate::format::{Drawing, LIMIT, Line, PLAIN, Part, Printed};
use crate::names::Names;
use crate::shared::name::RelationName;
use crate::shared::text::unrepeated;
use crate::write::{Graph, Write};

/// The graph of scripts as `graph` prints it; the relation that it is cut to, if any, and whether to what
/// this needs; whether its text tells all; and the names of the scripts' relations.
pub struct Ordered<'l> {
    pub graph: &'l Graph,
    pub cut: Option<(&'l RelationName, bool)>,
    pub all: bool,
    pub names: &'l Names<'l>,
}

impl Ordered<'_> {
    /// The line of `write`: `<id> <target> <- <relation>, ...`.
    pub fn line(&self, write: &Write) -> Line {
        let head = format!("{} {} <-", write.id, self.names.short(&write.target));
        Line::from(head).with(" ", write.reads.iter().map(|read| self.names.short(read)))
    }

    /// The layers of the writes, a line each: the first reads what no other write fills, and each other
    /// what those before it fill, one at least of the layer right before; by the relations that they fill;
    /// then how to ask what each reads.
    pub fn layers(&self) -> Vec<Line> {
        let layers = self.graph.layers().into_iter().enumerate();
        let lines = layers.map(|(at, writes)| {
            let noun = if writes.len() == 1 { "write" } else { "writes" };
            let head = format!("layer {}, {} {noun}:", at + 1, writes.len());
            let filled = unrepeated(writes.into_iter().map(|write| &write.target));
            Line::from(head).with(" ", filled.map(|relation| self.names.short(relation)))
        });
        let asked = "each write with what it reads: --all, --after <relation> or --before <relation>";
        lines.chain([Line::from(asked.to_string())]).collect()
    }

    /// The parts that tell what the scripts' reading and their order find, and the statements skipped.
    pub fn found(&self) -> [Part; 2] {
        let findings = self.graph.findings.iter().map(|finding| Line::of_finding(finding, self.names)).collect();
        let skipped = self.graph.skipped.lines().into_iter().map(Line::from).collect();
        [Part { lines: findings, noun: "findings" }, Part { lines: skipped, noun: "lines" }]
    }
}

impl Printed for Ordered<'_> {
    /// The lines of the writes, in migration order, or, where these are more than a text holds, those of
    /// their layers; then the parts that [`Ordered::found`] gives.
    fn parts(&self) -> Vec<Part> {
        let lines = self.graph.writes.iter().map(|scripted| self.line(&scripted.write));
        let none = self.cut.filter(|_| self.graph.writes.is_empty()).map(|(relation, upstream)| {
            let reads = if upstream { "" } else { ", and none reads it" };
            Line::from(format!("no write fills {}{reads}", self.names.short(relation)))
        });
        let writes = Part { lines: lines.chain(none).collect(), noun: "writes" };
        let whole = self.all || writes.size() <= LIMIT;
        let writes = if whole { writes } else { Part { lines: self.layers(), noun: "layers" } };
        std::iter::once(writes).chain(self.found()).collect()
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
