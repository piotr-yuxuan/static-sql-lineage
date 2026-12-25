// SPDX-License-Identifier: EUPL-1.2
//! How the commands print what they find: the formats, and the drawing of a text.

use std::collections::HashMap;

use clap::ValueEnum;
use serde_json::{Value, json};

use crate::shared::name::{Name, RelationName};

/// How a command prints what it finds: text for a person; JSON, one object; JSON Lines, a
/// line per item; CSV, a record per item; Mermaid and DOT, a drawing of its text.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Text,
    Json,
    Jsonl,
    Csv,
    Mermaid,
    Dot,
}

impl Format {
    /// `value`, a command's JSON object, in this format, JSON Lines and CSV listing its
    /// items: each element of each field that holds a list, and the value of each other
    /// field that is not `null`, the fields in the order of their names, each item named
    /// after its field less a final `s`; JSON Lines, a line per item, `{"<name>": <value>}`;
    /// CSV, by [`Format::comma_separated`] under `pointers`.
    pub fn rendered(self, value: Value, pointers: &[&str]) -> String {
        let fields = value.as_object().into_iter().flatten().filter(|(_, field)| !field.is_null());
        let items = fields.flat_map(|(name, field)| {
            let name = name.strip_suffix('s').unwrap_or(name);
            let elements = field.as_array().map_or(std::slice::from_ref(field), Vec::as_slice);
            elements.iter().map(move |element| (name, element))
        });
        match self {
            Format::Json => value.to_string(),
            Format::Jsonl => {
                items.map(|(name, element)| json!({ name: element }).to_string()).collect::<Vec<_>>().join("\n")
            }
            Format::Csv => Format::comma_separated(items.collect(), pointers),
            Format::Text | Format::Mermaid | Format::Dot => unreachable!("each command prints its own text"),
        }
    }

    /// The items that `Format::rendered` draws from a command's JSON, as CSV: a line of
    /// headings, then a record per item, each cell read by its heading's JSON pointer,
    /// nothing for `null`. Each heading after `item` is its pointer in `pointers` less its
    /// first `/`, every other `/` read as `_`.
    pub fn comma_separated(items: Vec<(&str, &Value)>, pointers: &[&str]) -> String {
        // A cell as RFC 4180 quotes it.
        let quoted = |text: String| {
            if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text }
        };
        let names = pointers.iter().map(|pointer| pointer[1..].replace('/', "_"));
        let names: Vec<String> = std::iter::once("item".to_string()).chain(names).collect();
        let mut lines = vec![names.join(",")];
        for (name, element) in items {
            let element = if element.is_object() { element.clone() } else { json!({ "value": element }) };
            let cell = |pointer: &str| {
                let found = element.pointer(pointer).filter(|value| !value.is_null());
                found.map_or(String::new(), |value| value.as_str().map_or_else(|| value.to_string(), str::to_string))
            };
            let cells = std::iter::once(name.to_string()).chain(pointers.iter().copied().map(cell));
            lines.push(cells.map(quoted).collect::<Vec<_>>().join(","));
        }
        lines.join("\n")
    }

    /// The marks of this format's drawing, as `docs/protocol.md` gives them; none for a format
    /// that does not draw.
    pub fn marks(self) -> Option<Marks> {
        match self {
            Format::Mermaid => Some(Marks {
                header: &["flowchart LR"],
                footer: &[],
                cluster: r#"subgraph c{id}["{label}"]"#,
                end: "end",
                node: r#"n{id}["{label}"]"#,
                note: r#"m{id}>"{label}"]"#,
                arrows: [
                    r#"n{id} ==>|"{label}"| n{to}"#,
                    r#"n{id} -->|"{label}"| n{to}"#,
                    r#"n{id} -.->|"{label}"| n{to}"#,
                    r#"n{id} -->|"{label}"| n{to}"#,
                ],
                escapes: &[
                    ('"', "#34;"),
                    ('#', "#35;"),
                    ('&', "#38;"),
                    ('<', "#60;"),
                    ('>', "#62;"),
                    ('`', "#96;"),
                    ('\n', "#10;"),
                ],
            }),
            Format::Dot => Some(Marks {
                header: &["digraph lineage {", "rankdir=LR;"],
                footer: &["}"],
                cluster: "subgraph cluster_{id} {\nlabel=\"{label}\";",
                end: "}",
                node: r#"n{id} [label="{label}"];"#,
                note: r#"m{id} [label="{label}", shape=note];"#,
                arrows: [
                    r#"n{id} -> n{to} [label="{label}", style=bold];"#,
                    r#"n{id} -> n{to} [label="{label}", style=solid];"#,
                    r#"n{id} -> n{to} [label="{label}", style=dotted];"#,
                    r#"n{id} -> n{to} [label="{label}"];"#,
                ],
                escapes: &[('"', r#"\""#), ('\\', r"\\")],
            }),
            Format::Text | Format::Json | Format::Jsonl | Format::Csv => None,
        }
    }
}

/// What a command finds, which prints in every format.
pub trait Printed {
    /// The headings of its CSV after `item`, as the JSON pointers that they read in an item's
    /// value.
    const HEADINGS: &'static [&'static str];

    /// The lines of its text.
    fn lines(&self) -> Vec<String>;

    /// The drawing of its text.
    fn drawing(&self) -> Drawing<'_>;

    /// Its JSON object.
    fn json(&self) -> Value;

    /// What it prints in `format`: its drawing, by the format's marks; its lines; or its JSON
    /// object, as [`Format::rendered`] gives it under its headings.
    fn printed(&self, format: Format) -> String {
        match format.marks() {
            Some(marks) => self.drawing().printed(&marks),
            None if format == Format::Text => self.lines().join("\n"),
            None => format.rendered(self.json(), Self::HEADINGS),
        }
    }
}

/// The syntax of one drawing format: the lines of its header and of its footer; a cluster's
/// opening, with `{id}` and `{label}`, and its end; a node and a note, with `{id}` and
/// `{label}`; the arrows of `copy`, `derive` and `rows`, then a plain one, with `{id}`, the
/// parent's, `{to}`, the child's, and `{label}`; and the escapes of a label, each a character
/// and the text written for it.
pub struct Marks {
    header: &'static [&'static str],
    footer: &'static [&'static str],
    cluster: &'static str,
    end: &'static str,
    node: &'static str,
    note: &'static str,
    arrows: [&'static str; 4],
    escapes: &'static [(char, &'static str)],
}

impl Marks {
    /// The index of the plain arrow among `arrows`.
    pub const PLAIN: usize = 3;

    /// `label`, each character that has an escape written as its escape, one character at a
    /// time, so that no escape is escaped again.
    pub fn escaped(&self, label: &str) -> String {
        label.chars().fold(String::new(), |mut escaped, character| {
            match self.escapes.iter().find(|(escapable, _)| *escapable == character) {
                Some((_, text)) => escaped.push_str(text),
                None => escaped.push(character),
            }
            escaped
        })
    }
}

/// A drawing of a command's text, as `docs/protocol.md` gives it: its clusters, each a label
/// and its nodes, keyed by their relation; its nodes, each a label, keyed by their relation
/// and column, those of a relation with no column in no cluster; its arrows, each from a node
/// to a node, with its label and the index of its mark among a [`Marks`]'s arrows; its notes.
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
    /// that order, with `label` and `mark`, the index of its mark among a [`Marks`]'s arrows.
    pub fn arrow(&mut self, ends: [(&'a RelationName, Option<&'a Name>); 2], label: String, mark: usize) {
        let [from, to] = ends.map(|end| self.node(end));
        self.arrows.push((from, to, label, mark));
    }

    /// Adds a note that holds `line`.
    pub fn note(&mut self, line: String) {
        self.notes.push(line);
    }

    /// The drawing spelled with `marks`, as `docs/protocol.md` orders it: the header; each
    /// cluster with its nodes; the nodes in no cluster; the arrows; the notes; the footer.
    pub fn printed(&self, marks: &Marks) -> String {
        // `template` with `{id}` the number of the item at `at`, from 1, then `{label}`
        // `label` escaped, last, so that no label is read as part of a template.
        let filled = |template: &str, at: usize, label: &str| {
            template.replace("{id}", &(at + 1).to_string()).replace("{label}", &marks.escaped(label))
        };
        let node = |at: usize| filled(marks.node, at, &self.nodes[at]);
        let mut lines: Vec<String> = marks.header.iter().map(ToString::to_string).collect();
        for (at, (label, nodes)) in self.clusters.iter().enumerate() {
            lines.push(filled(marks.cluster, at, label));
            lines.extend(nodes.iter().copied().map(node));
            lines.push(marks.end.to_string());
        }
        lines.extend(self.apart.iter().copied().map(node));
        for (from, to, label, mark) in &self.arrows {
            lines.push(filled(&marks.arrows[*mark].replace("{to}", &(to + 1).to_string()), *from, label));
        }
        lines.extend(self.notes.iter().enumerate().map(|(at, note)| filled(marks.note, at, note)));
        lines.extend(marks.footer.iter().map(ToString::to_string));
        lines.join("\n")
    }
}
