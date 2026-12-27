// SPDX-License-Identifier: EUPL-1.2
//! Edges: how a column of a relation that a write reads reaches a column of its target.

use polyglot_sql::expressions::{Expression, JoinKind};
use polyglot_sql::{QueryAnalysis, TransformKind};
use serde::Serialize;

use crate::answer::{Gap, GapReason, Reach, Reaching, Routes};
use crate::engine::known::Known;
use crate::engine::query::Unmatched;
use crate::engine::scoped::ClauseUse;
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

    /// The kind of a projection's upstream reference, by the strongest transform on its
    /// path; none for a constant.
    pub fn of(transform: TransformKind) -> Option<Kind> {
        match transform {
            TransformKind::Direct | TransformKind::Star => Some(Kind::Copy),
            TransformKind::Cast | TransformKind::Expression | TransformKind::Aggregation => Some(Kind::Derive),
            TransformKind::Constant => None,
        }
    }

    /// The kind with which a step's own `expression` gives its column: copy for a column,
    /// aliased or not, derive for anything else.
    pub fn expressed(mut expression: &Expression) -> Kind {
        loop {
            expression = match expression {
                Expression::Alias(alias) => &alias.this,
                Expression::Paren(paren) => &paren.this,
                Expression::Column(_) => return Kind::Copy,
                _ => return Kind::Derive,
            };
        }
    }

    /// The kinds of the left and right sides of a key that a join of kind `join` merges
    /// into a `coalesce` of both: an inner join copies both; a full one derives from both,
    /// as `coalesce` does. An outer join's key is the column of the side that it keeps.
    pub fn sides(join: JoinKind) -> Option<(Kind, Kind)> {
        match join {
            JoinKind::Inner | JoinKind::Natural => Some((Kind::Copy, Kind::Copy)),
            JoinKind::Full | JoinKind::NaturalFull => Some((Kind::Derive, Kind::Derive)),
            _ => None,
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
    /// The edge that `found`, a reference that `reach` gives, makes to `child`, the end of the
    /// output column that it reaches, from the end that [`Reach::end_of`] gives, of the kind
    /// with which `reach` says that it does, its paths not known yet. None where it makes none, as
    /// where a target whose own row the query reads (Q4) decides rows; or the gap that it leaves.
    pub fn of_reaching(
        found: &Reaching,
        reach: &Reach,
        child: &End,
        catalog: &dyn Known,
        folded: &[(End, Name)],
    ) -> Result<Option<Edge>, Gap> {
        let gap = |reason, detail| Gap::of(reason, Some(child.column.clone()), detail);
        let read = reach.end_of(found.reference, catalog, folded);
        let Some(parent) = read.map_err(|detail| gap(GapReason::UnresolvedReference, detail))? else { return Ok(None) };
        let kind = found.value.map_or(Some(Kind::Rows), |kind| reach.kind(found.index, &parent, kind, catalog));
        let unsaid = "the engine's lineage does not say how its values reach it";
        let kind = kind.ok_or_else(|| gap(GapReason::UnattributedUse, unsaid.to_string()))?;
        let source = found.reference.source_name.as_deref().unwrap_or_default();
        let itself = kind == Kind::Rows && reach.query.own.is_some_and(|own| own.reported_as(source));
        Ok((!itself).then(|| Edge { parent, child: child.clone(), kind, paths: None }))
    }

    /// The edges to `children`, the ends of a write's output columns in their order, and
    /// the gaps, from the engine's `analysis` of its query, by the references that `reach` gives of
    /// it, as [`Edge::of_reaching`] reads each, with the paths that [`Routes::paths`] gives; one
    /// edge per pair of columns, of the first kind. Then each use from which it keeps an edge, with
    /// the edge.
    pub fn of_analysis<'a>(
        analysis: &'a QueryAnalysis,
        reach: &Reach,
        children: &[End],
        catalog: &dyn Known,
        folded: &[(End, Name)],
    ) -> (Vec<Edge>, Vec<Gap>, Vec<(ClauseUse<'a>, Edge)>) {
        let (routes, (found, mut gaps)) = (Routes::of(reach, catalog), reach.references(analysis));
        let (mut edges, mut uses) = (Vec::new(), Vec::new());
        for found in found {
            match Edge::of_reaching(&found, reach, &children[found.index], catalog, folded) {
                Ok(Some(edge)) => {
                    let paths = routes.paths(found.index, &edge.parent, found.used.as_ref());
                    uses.extend(found.used.zip(Some(edge.clone())));
                    edges.push((Some(found.index), Edge { paths, ..edge }));
                }
                Ok(None) => {}
                Err(gap) => gaps.push(gap),
            }
        }
        (Edge::ordered(edges), gaps, uses)
    }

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
