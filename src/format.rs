// SPDX-License-Identifier: EUPL-1.2
//! How the commands print what they find: the formats, and the drawing of a text.

use std::collections::HashMap;

use serde_json::Value;

use crate::shared::name::{Name, RelationName};

/// How a command prints what it finds: as text; as JSON, one object; or as a drawing of its text, in
/// Mermaid.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
    Mermaid,
}

/// What a command finds, which prints in every format.
pub trait Printed {
    /// The lines of its text.
    fn lines(&self) -> Vec<String>;

    /// The drawing of its text.
    fn drawing(&self) -> Drawing<'_>;

    /// Its JSON object.
    fn json(&self) -> Value;

    /// What it prints in `format`: its lines, its JSON object or its drawing.
    fn printed(&self, format: Format) -> String {
        match format {
            Format::Text => self.lines().join("\n"),
            Format::Json => self.json().to_string(),
            Format::Mermaid => self.drawing().printed(),
        }
    }
}

/// The arrows of a drawing, in Mermaid, up to their labels and after: those of `copy`, `derive` and
/// `rows`, then a plain one.
const ARROWS: [&str; 4] = ["==>", "-->", "-.->", "-->"];

/// The index of the plain arrow.
pub const PLAIN: usize = 3;

/// A drawing of a command's text, as `docs/protocol.md` gives it: its clusters, each a label
/// and its nodes, keyed by their relation; its nodes, each a label, keyed by their relation
/// and column, those of a relation with no column in no cluster; its arrows, each from a node
/// to a node, with its label and the index of its arrow; its notes.
#[derive(Default)]
pub struct Drawing<'a> {
    clusters: Vec<(String, Vec<usize>)>,
    grouped: HashMap<&'a RelationName, usize>,
    nodes: Vec<String>,
    found: HashMap<(&'a RelationName, Option<&'a Name>), usize>,
    apart: Vec<usize>,
    arrows: Vec<(usize, usize, String, usize)>,
    notes: Vec<String>,
}

impl<'a> Drawing<'a> {
    /// The index of the node of a relation's column, or of a relation, added at its first
    /// appearance and labeled as then met: a column's in its relation's cluster, which its
    /// relation's first column adds, labeled as then met; a relation's in no cluster.
    pub fn node(&mut self, (relation, column): (&'a RelationName, Option<&'a Name>)) -> usize {
        let at = *self.found.entry((relation, column)).or_insert(self.nodes.len());
        if at < self.nodes.len() {
            return at;
        }
        let Some(column) = column else {
            self.nodes.push(relation.to_string());
            self.apart.push(at);
            return at;
        };
        let cluster = *self.grouped.entry(relation).or_insert(self.clusters.len());
        if cluster == self.clusters.len() {
            self.clusters.push((relation.to_string(), Vec::new()));
        }
        self.nodes.push(column.to_string());
        self.clusters[cluster].1.push(at);
        at
    }

    /// Adds an arrow between `ends`, from the node of the parent to that of the child, added in
    /// that order, with `label` and `mark`, the index of its arrow.
    pub fn arrow(&mut self, ends: [(&'a RelationName, Option<&'a Name>); 2], label: String, mark: usize) {
        let [from, to] = ends.map(|end| self.node(end));
        self.arrows.push((from, to, label, mark));
    }

    /// Adds a note that holds `line`.
    pub fn note(&mut self, line: String) {
        self.notes.push(line);
    }

    /// `label`, each character that Mermaid reads as its own written as the code of that character.
    pub fn escaped(label: &str) -> String {
        label.chars().fold(String::new(), |mut escaped, character| {
            match character {
                '"' | '#' | '&' | '<' | '>' | '`' | '\n' => escaped.push_str(&format!("#{};", u32::from(character))),
                _ => escaped.push(character),
            }
            escaped
        })
    }

    /// The drawing in Mermaid, as `docs/protocol.md` orders it: each cluster with its nodes; the
    /// nodes in no cluster; the arrows; the notes. Each is numbered from 1.
    pub fn printed(&self) -> String {
        let node = |at: &usize| format!("n{}[\"{}\"]", at + 1, Drawing::escaped(&self.nodes[*at]));
        let mut lines = vec!["flowchart LR".to_string()];
        for (at, (label, nodes)) in self.clusters.iter().enumerate() {
            lines.push(format!("subgraph c{}[\"{}\"]", at + 1, Drawing::escaped(label)));
            lines.extend(nodes.iter().map(node));
            lines.push("end".to_string());
        }
        lines.extend(self.apart.iter().map(node));
        let arrows = self.arrows.iter();
        lines.extend(arrows.map(|(from, to, label, mark)| {
            format!("n{} {}|\"{}\"| n{}", from + 1, ARROWS[*mark], Drawing::escaped(label), to + 1)
        }));
        let notes = self.notes.iter().enumerate();
        lines.extend(notes.map(|(at, note)| format!("m{}>\"{}\"]", at + 1, Drawing::escaped(note))));
        lines.join("\n")
    }
}
