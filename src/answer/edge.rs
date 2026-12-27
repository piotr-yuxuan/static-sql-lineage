// SPDX-License-Identifier: EUPL-1.2
//! Edges: how a column of a relation that a write reads reaches a column of its target.

use serde::Serialize;

use crate::engine::query::Unmatched;
use crate::shared::end::End;
use crate::shared::name::Name;

/// How a parent column reaches a child column, in the order in which one is kept when
/// several apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Copy,
    Derive,
    Rows,
}

impl Kind {
    /// Whether an edge of this kind gives its child a value, rather than decide its rows.
    pub fn bears_value(self) -> bool {
        self != Kind::Rows
    }

    /// The kinds with which the two sides of a key are read, where the key is read with this one, by the rows
    /// that its join keeps: that of the side whose rows are all kept gives the value, the other one deciding
    /// the rows; both give it, where only matches are kept; and it is computed from both, where all are.
    pub fn of_sides(self, kept: Unmatched) -> [Kind; 2] {
        match kept {
            Unmatched::Neither => [self, self],
            Unmatched::Left => [self, Kind::Rows],
            Unmatched::Right => [Kind::Rows, self],
            Unmatched::Both => [self.max(Kind::Derive); 2],
        }
    }
}

/// `(parent relation, column) -> (child relation, column)`, with its kind and its paths:
/// none where they are not known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Edge {
    pub parent: End,
    pub child: End,
    pub kind: Kind,
    pub paths: Paths,
}

/// An edge's paths, none where they are not known.
pub type Paths = Option<Vec<Vec<Hop>>>;

/// A hop of a path: the index of its step among its answer's steps, the step's column,
/// none where it has no name or the hop reaches the step's rows, and the kind with which
/// the column is reached.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Hop {
    pub step: usize,
    pub column: Option<Name>,
    pub kind: Kind,
}

impl Edge {
    /// A write's `edges`, placed by their child's index among the write's output columns,
    /// an edge whose child has no index there being none of the write's: ordered by that
    /// index, then by the parent's spelling and the child's, as protocol 1 orders edges,
    /// then by their kind; the first of each pair of ends, with the paths of all of them,
    /// each once, ordered by their hops' steps, columns and kinds, unknown where those of
    /// one are.
    pub fn ordered(mut edges: Vec<(Option<usize>, Edge)>) -> Vec<Edge> {
        edges.retain(|(index, _)| index.is_some());
        edges.sort_by_cached_key(|(index, Edge { parent, child, kind, .. })| {
            (*index, parent.key(), child.column.to_string(), *kind)
        });
        let hops = |path: &Vec<Hop>| {
            path.iter().map(|hop| (hop.step, hop.column.as_ref().map(Name::to_string), hop.kind)).collect::<Vec<_>>()
        };
        let pairs = edges.chunk_by(|(_, one), (_, other)| (&one.parent, &one.child) == (&other.parent, &other.child));
        let merged = pairs.map(|pair| {
            let paths: Option<Vec<Vec<Vec<Hop>>>> = pair.iter().map(|(_, edge)| edge.paths.clone()).collect();
            let mut paths = paths.map(|paths| paths.concat());
            paths.iter_mut().for_each(|paths| {
                paths.sort_by_cached_key(hops);
                paths.dedup();
            });
            Edge { paths, ..pair[0].1.clone() }
        });
        merged.collect()
    }
}
