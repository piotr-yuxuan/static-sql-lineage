// SPDX-License-Identifier: EUPL-1.2
//! How what nothing in scripts uses prints.

use std::cmp::Reverse;

use serde_json::{Value, json};

use crate::format::{Drawing, Line, Part, Printed};
use crate::shared::end::End;
use crate::shared::text::grouped;
use crate::syncs::column_is_followed::Unused;
use crate::walk::Followed;

/// What nothing in scripts uses, as `unused` prints it, with the whole lineage of the scripts, whose gaps,
/// refusals and findings it tells.
pub struct Idle<'l> {
    pub unused: Unused<'l>,
    pub whole: Followed<'l>,
}

impl Idle<'_> {
    /// The part that tells `ends`, some columns: `head`, with their number, then a line for each relation, the
    /// one that has the most of them first.
    pub fn listed(&self, head: &str, ends: &[End]) -> Part {
        let mut relations = grouped(ends, |end| &end.relation);
        relations.sort_by_key(|(_, ends)| Reverse(ends.len()));
        let line = |(relation, ends): (_, Vec<&End>)| {
            let columns = ends.into_iter().map(|end| self.whole.names.plain(&end.column));
            Line::from(format!("  {}:", self.whole.names.short(relation))).with(" ", columns)
        };
        let head = Line::from(format!("{head} ({})", ends.len()));
        Part { lines: std::iter::once(head).chain(relations.into_iter().map(line)).collect(), noun: "relations" }
    }
}

impl Printed for Idle<'_> {
    /// What nobody can tell from scripts; the relations that none of them reads; the columns that lead to none
    /// of these, those that none names, those that one names, then those of which something hides a use; and
    /// what [`Followed::hidden`] tells.
    fn parts(&self) -> Vec<Part> {
        let Unused { relations, unnamed, named, untold } = &self.unused;
        let (gathered, graph) = (self.whole.gathered, self.whole.graph);
        let unnamed_read = graph.writes.iter().any(|scripted| scripted.write.unnamed);
        let head = match gathered.unread() || unnamed_read || graph.skipped.total() > 0 || !untold.is_empty() {
            true => "no write uses what follows, but what is told at the end may, or a dashboard",
            false => "no statement of these files uses what follows, but a dashboard or another query may",
        };
        let own = "a column under a DISTINCT, or in a UNION without ALL, decides the rows of its own relation too";
        let short = relations.iter().map(|relation| self.whole.names.short(relation));
        let read = Line::from(format!("relations that no other write reads ({}):", relations.len())).with(" ", short);
        let mut parts = vec![
            Part { lines: vec![Line::from(head.to_string()), Line::from(own.to_string()), read], noun: "lines" },
            self.listed("columns that no write names, and that lead to none of these relations", unnamed),
            self.listed("columns that a write names, but that lead to none of these relations", named),
        ];
        if !untold.is_empty() {
            parts.push(self.listed("columns of which what is told below may hide a use", untold));
        }
        parts.into_iter().chain(self.whole.hidden()).collect()
    }

    /// These relations and these columns, each kind under its name; and what may hide a use, as `lineage` gives
    /// it.
    fn json(&self) -> Value {
        let Unused { relations, unnamed, named, untold } = &self.unused;
        let mut value = json!({"relations": relations, "unnamed": unnamed, "named": named, "untold": untold});
        let whole = self.whole.json();
        for field in ["gaps", "refusals", "not_read", "replaced_twice", "cycles", "skipped", "skipped_by"] {
            value[field] = whole[field].clone();
        }
        value
    }

    /// Each line of its text, a note.
    fn drawing(&self) -> Drawing<'_> {
        let mut drawing = Drawing::default();
        drawing.notes(&self.parts());
        drawing
    }
}
