// SPDX-License-Identifier: EUPL-1.2
//! How the commands print what they find: the formats, and the drawing of a text.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::names::Names;
use crate::shared::name::{Name, RelationName};
use crate::shared::text::{listing, one_line};
use crate::write::{Finding, Skipped};

/// How a command prints what it finds: as text; as JSON, one object; or as a drawing of its text, in
/// Mermaid.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
    Mermaid,
}

/// The most characters that a text holds, unless `--all` is given.
pub const LIMIT: usize = 4_000;

/// The least width to which a line is cut, so that it still says something.
const WIDTH: usize = 200;

/// The room of the line that counts those that a part leaves out.
const COUNT: usize = 40;

/// What a command finds, which prints in every format.
pub trait Printed {
    /// The parts of its text.
    fn parts(&self) -> Vec<Part>;

    /// The drawing of what it finds.
    fn drawing(&self) -> Drawing<'_>;

    /// Its JSON object.
    fn json(&self) -> Value;

    /// What it prints in `format`: its text, of `limit` characters at most, if any, its JSON object
    /// or its drawing.
    fn printed(&self, format: Format, limit: Option<usize>) -> String {
        match format {
            Format::Text => Part::fitted(&self.parts(), limit).join("\n"),
            Format::Json => self.json().to_string(),
            Format::Mermaid => self.drawing().printed(),
        }
    }
}

/// A part of a text: its lines, the most telling first, and what they are, as a count of those left
/// out names them.
pub struct Part {
    pub lines: Vec<Line>,
    pub noun: &'static str,
}

/// `value`, a command's JSON object, with the fields that `skipped`, the statements that scripts do not read, give it:
/// `skipped`, their number, and `skipped_by`, each keyword with its count.
pub fn with_skipped(mut value: Value, skipped: &Skipped) -> Value {
    value["skipped"] = json!(skipped.total());
    value["skipped_by"] =
        skipped.counts().map(|(keyword, count)| json!({"keyword": keyword, "count": count})).collect();
    value
}

/// What to do with the queries among `skipped`; none where there is none.
pub fn advice(skipped: &Skipped) -> Option<String> {
    let queries = skipped.queries();
    let advice = "neither they nor the names of their files say which relation they fill, so give each as `create \
                  view <relation> as <query>;`; `static-sql-lineage --help` does it for a dbt project";
    (queries > 0).then(|| format!("queries without a target: {queries}; {advice}"))
}

/// A line of a text: what opens it, then its items, each with what separates it from what is before;
/// and whether it only points to what an option tells, so that it is the first to be cut.
pub struct Line {
    head: String,
    items: Vec<String>,
    aside: bool,
}

impl From<String> for Line {
    /// The line that is `head` alone.
    fn from(head: String) -> Line {
        Line { head, items: Vec::new(), aside: false }
    }
}

impl Line {
    /// The line that tells `finding`: its kind and a colon, then its place, with its detail or its
    /// relation; its writes, then their relations; or its relation, then its writes.
    pub fn of_finding(finding: &Finding, names: &Names) -> Line {
        match finding {
            Finding::Refused { place, detail } => Line::from(format!("refused: {place} {}", one_line(detail))),
            Finding::NotRead { place, detail } => Line::from(format!("not_read: {place} {}", one_line(detail))),
            Finding::DeclaredTwice { place, relation } => {
                Line::from(format!("declared_twice: {place} {}", names.short(relation)))
            }
            Finding::Cycle { writes, relations } => {
                let relations = relations.iter().map(|relation| names.short(relation));
                Line::from("cycle:".to_string()).with(" ", writes.iter().cloned()).with(" of ", relations)
            }
            Finding::ReplacedTwice { relation, writes } => {
                Line::from(format!("replaced_twice: {} by", names.short(relation))).with(" ", writes.iter().cloned())
            }
        }
    }

    /// The line, then `items`, `before` before the first and `, ` before each other.
    pub fn with(mut self, before: &str, items: impl IntoIterator<Item = String>) -> Line {
        let items = items.into_iter().enumerate();
        self.items
            .extend(items.map(|(at, item)| if at == 0 { format!("{before}{item}") } else { format!(", {item}") }));
        self
    }

    /// The line, then `items` under `label`, after `; ` where they are not its first.
    pub fn under(self, label: &str, items: impl IntoIterator<Item = String>) -> Line {
        let before = if self.items.is_empty() { format!(" {label} ") } else { format!("; {label} ") };
        self.with(&before, items)
    }

    /// The line as one that only points to what an option tells.
    pub fn aside(self) -> Line {
        Line { aside: true, ..self }
    }

    /// The line's text in a text that does not hold whole, in `width` characters at most, and in
    /// [`WIDTH`] where it is aside.
    pub fn cut(&self, width: usize) -> String {
        self.text(if self.aside { width.min(WIDTH) } else { width })
    }

    /// The line's text, in `width` characters at most: whole where it holds; else its head and the items
    /// that do, one at least, with the number of the others; or, where these do not hold, cut anywhere.
    pub fn text(&self, width: usize) -> String {
        let texts: Vec<&str> = std::iter::once(&self.head).chain(&self.items).map(String::as_str).collect();
        let sizes: Vec<usize> = texts.iter().map(|text| text.chars().count()).collect();
        if sizes.iter().sum::<usize>() <= width {
            return texts.concat();
        }
        let mut end = COUNT;
        let holds = |size: &&usize| {
            end += **size;
            end <= width
        };
        let held = sizes.iter().take_while(holds).count();
        if held > 1 {
            return format!("{}, +{} more (--all)", texts[..held].concat(), texts.len() - held);
        }
        texts.concat().chars().take(width.saturating_sub(COUNT)).chain("... (--all)".chars()).collect()
    }
}

impl Part {
    /// The part that tells `skipped`, the statements that scripts do not read: their number, with the count of each
    /// keyword, and what [`advice`] says.
    pub fn of_skipped(skipped: &Skipped) -> Part {
        let listed = listing(skipped.counts().map(|(keyword, count)| format!("{keyword} {count}")));
        let listed = if listed.is_empty() { listed } else { format!(" ({listed})") };
        let told = Line::from(format!("skipped: {}{listed}", skipped.total()));
        Part { lines: std::iter::once(told).chain(advice(skipped).map(Line::from)).collect(), noun: "lines" }
    }

    /// The characters that its lines take, whole.
    pub fn size(&self) -> usize {
        self.lines.iter().map(|line| printed_size(line.text(usize::MAX))).sum()
    }

    /// The lines of `parts`, all whole without a `limit`, or where they hold in as many characters; else
    /// in as many at most: those aside are cut, then the parts that hold in an equal share of it are
    /// whole, and the others share the rest.
    pub fn fitted(parts: &[Part], limit: Option<usize>) -> Vec<String> {
        let whole: Vec<String> = parts.iter().flat_map(|part| &part.lines).map(|line| line.text(usize::MAX)).collect();
        let size: usize = parts.iter().map(Part::size).sum();
        let Some(limit) = limit.filter(|limit| size > *limit) else { return whole };
        let all: Vec<Vec<String>> =
            parts.iter().map(|part| part.lines.iter().map(|line| line.cut(usize::MAX)).collect()).collect();
        let sizes: Vec<Vec<usize>> = all.iter().map(|lines| lines.iter().map(printed_size).collect()).collect();
        let totals: Vec<usize> = sizes.iter().map(|sizes| sizes.iter().sum()).collect();
        let share = level(&totals, limit);
        let fitted = parts.iter().zip(all).zip(sizes.iter().zip(totals));
        let fitted =
            fitted.map(|((part, lines), (sizes, total))| if total <= share { lines } else { part.cut(sizes, share) });
        fitted.collect::<Vec<_>>().concat()
    }

    /// The part's first lines, whose whole sizes are `sizes`, in `room` characters, each cut to a
    /// width that leaves room for the others, then the number of those left out.
    pub fn cut(&self, sizes: &[usize], room: usize) -> Vec<String> {
        let mut room = room.saturating_sub(COUNT);
        let width = level(sizes, room).max(WIDTH.min(room)).saturating_sub(1);
        let mut lines = Vec::new();
        for line in &self.lines {
            let text = line.cut(width);
            let size = printed_size(&text);
            if size > room {
                lines.push(format!("+{} more {} (--all)", self.lines.len() - lines.len(), self.noun));
                break;
            }
            room -= size;
            lines.push(text);
        }
        lines
    }
}

/// The characters that `line` takes in a text, with the end of the line.
fn printed_size(line: impl AsRef<str>) -> usize {
    line.as_ref().chars().count() + 1
}

/// The size to which each of `sizes` is cut, where it is greater, so that together they hold in
/// `room`.
fn level(sizes: &[usize], room: usize) -> usize {
    let mut sorted = sizes.to_vec();
    sorted.sort_unstable();
    let mut left = room;
    for (at, size) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - at);
        if *size > share {
            return share;
        }
        left -= size;
    }
    room
}

/// The arrows of a drawing, in Mermaid, up to their labels and after: those of `copy`, `derive` and
/// `rows`, then a plain one.
const ARROWS: [&str; 4] = ["==>", "-->", "-.->", "-->"];

/// The index of the plain arrow.
pub const PLAIN: usize = 3;

/// A drawing of a command's text, as `docs/reference/protocol.md` gives it: its clusters, each a label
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

    /// Adds each line of `parts`, whole, as a note.
    pub fn notes(&mut self, parts: &[Part]) {
        self.notes.extend(Part::fitted(parts, None));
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

    /// The drawing in Mermaid, as `docs/reference/protocol.md` orders it: each cluster with its nodes; the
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
