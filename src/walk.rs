// SPDX-License-Identifier: EUPL-1.2
//! How a walk over the lineage of scripts prints.

use serde_json::{Value, json};

use crate::answer::{Edge, Kind};
use crate::format::{Drawing, Printed};
use crate::lineage::Walk;
use crate::shared::text::{listing, spelled};
use crate::syncs::column_is_followed::Hiding;
use crate::write::{Finding, Skipped};

/// A walk as `trace`, `uses` and `lineage` print it: the column or the step's column that it is
/// from, `null` for the whole lineage; the walk; and the statements of the scripts skipped.
pub struct Followed<'l> {
    pub from: Value,
    pub walk: Walk<'l, Kind, Hiding<'l>>,
    pub skipped: &'l Skipped,
}

impl Followed<'_> {
    /// Whether the walk lists a refusal, a write's or a script's refused statement.
    pub fn refused(&self) -> bool {
        let refuses =
            |hiding: &&Hiding| matches!(hiding, Hiding::Refusal(..) | Hiding::Finding(Finding::Refused { .. }));
        self.walk.hiding.iter().any(refuses)
    }

    /// The findings of `kind` as JSON, each as `graph` gives it, less its kind.
    pub fn found(&self, kind: &str) -> Vec<Value> {
        let found = self.walk.hiding.iter().filter_map(|hiding| {
            let Hiding::Finding(finding) = hiding else { return None };
            let mut value = json!(finding);
            (value.as_object_mut()?.remove("kind")? == kind).then_some(value)
        });
        found.collect()
    }
}

impl Printed for Followed<'_> {
    /// An edge's fields, its ends' within them, a gap's, a refusal's, a finding's,
    /// those of the column or step that the walk is from, a keyword's with its count, and `value`,
    /// a cycle's list or the count of statements skipped.
    const HEADINGS: &'static [&'static str] = &[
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

    /// The column or step that the walk is from, its edges, its gaps, its refusals, its findings,
    /// each kind under its name, its cycles and, from a step, its write's edges of unknown paths,
    /// with the fields of [`Skipped::told_in`].
    fn json(&self) -> Value {
        let edges = self.walk.edges.iter().map(|(edge, depth)| {
            let (parent, child, kind, writes) = (edge.parent, edge.child, edge.kind, &edge.writes);
            json!({"parent": parent, "child": child, "kind": kind, "writes": writes, "depth": depth})
        });
        let (mut gaps, mut refusals, mut unknown) = (Vec::new(), Vec::new(), Vec::new());
        for hiding in &self.walk.hiding {
            match hiding {
                Hiding::Gap(write, gap) => {
                    let (reason, relation, column) = (gap.reason, &gap.relation, &gap.column);
                    gaps.push(json!({"write": write, "reason": reason, "relation": relation, "column": column}));
                }
                Hiding::Refusal(write, refusal) => refusals.push(json!({"write": write, "reason": refusal.reason})),
                Hiding::PathsUnknown(write, count) => unknown.push(json!({"write": write, "count": count})),
                Hiding::Finding(_) => {}
            }
        }
        refusals.extend(self.found("refused"));
        let mut value = json!({
            "column": self.from,
            "edges": edges.collect::<Vec<_>>(),
            "gaps": gaps,
            "refusals": refusals,
            "not_read": self.found("not_read"),
            "replaced_twice": self.found("replaced_twice"),
            "cycles": self.walk.cycles,
        });
        if self.from.get("step").is_some() {
            value["paths_unknown"] = json!(unknown);
        }
        self.skipped.told_in(value)
    }

    /// The drawing of the walk's text: each edge an arrow from its parent's node to its child's,
    /// labeled with its kind and marked by it, each other line a note.
    fn drawing(&self) -> Drawing<'_> {
        let mut drawing = Drawing::default();
        for (at, line) in self.lines().into_iter().enumerate() {
            match self.walk.edges.get(at) {
                Some((edge, _)) => {
                    let ends = [edge.parent, edge.child].map(|end| (&end.relation, Some(&end.column)));
                    // The arrows of `Marks` are in the order of the kinds.
                    drawing.arrow(ends, spelled(&edge.kind), edge.kind as usize);
                }
                None => drawing.note(line),
            }
        }
        drawing
    }

    /// The lines of the walk's text: one per edge, indented by two spaces for each depth after
    /// the first, with the ids of its writes; then one per gap, per refusal of the writes met,
    /// for the step's write's edges of unknown paths, per finding, and per cycle, after its kind and
    /// a colon; then [`Skipped::lines`].
    fn lines(&self) -> Vec<String> {
        let edges = self.walk.edges.iter().map(|(edge, depth)| {
            let text = Edge::text(edge.parent, edge.child, edge.kind);
            format!("{}{text} {}", "  ".repeat(depth - 1), listing(&edge.writes))
        });
        let (mut gaps, mut refusals, mut findings) = (Vec::new(), Vec::new(), Vec::new());
        for hiding in &self.walk.hiding {
            match hiding {
                Hiding::Gap(write, gap) => gaps.push(format!("gap: {write} {gap}")),
                Hiding::Refusal(write, refusal) => refusals.push(format!("refused: {write} {}", refusal.reason)),
                Hiding::PathsUnknown(write, count) => refusals.push(format!("paths_unknown: {write} {count}")),
                Hiding::Finding(finding) => findings.push(finding.to_string()),
            }
        }
        let cycles = self.walk.cycles.iter().map(|cycle| format!("cycle: {}", listing(cycle)));
        edges.chain(gaps).chain(refusals).chain(findings).chain(cycles).chain(self.skipped.lines()).collect()
    }
}
