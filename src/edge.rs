// SPDX-License-Identifier: EUPL-1.2
//! Edges: how a column of a relation that a write reads reaches a column of its target.

use std::fmt;

use polyglot_sql::expressions::JoinKind;
use polyglot_sql::scope::SourceKind;
use polyglot_sql::{ColumnReferenceFact, QueryAnalysis, ReferenceConfidence, TransformKind};
use serde::Serialize;

use crate::answer::{Gap, GapReason};
use crate::engine::known::Known;
use crate::shared::name::{Name, RelationName};
use crate::shared::text::spelled;
use crate::write::{ClauseUse, Reach, Reaching, Routes};

/// How a parent column reaches a child column, in the order in which one is kept when
/// several apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Copy,
    Derive,
    Rows,
}

impl Kind {
    /// The kind of a projection's upstream reference, by the strongest transform on its
    /// path; none for a constant.
    pub fn of(transform: TransformKind) -> Option<Kind> {
        match transform {
            TransformKind::Direct | TransformKind::Star => Some(Kind::Copy),
            TransformKind::Cast | TransformKind::Expression | TransformKind::Aggregation => Some(Kind::Derive),
            TransformKind::Constant => None,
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

/// One end of an edge: a relation and one of its columns, compared as names, spelled as
/// the catalog or the write that made them known spells them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct End {
    pub relation: RelationName,
    pub column: Name,
}

impl fmt::Display for End {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{}.{}", self.relation, self.column)
    }
}

impl End {
    /// The column, reported as `column`, of the one known relation among `relations` that
    /// the engine reports as `source`: none for a relation unknown to the catalog, whose
    /// gap says it; the engine's text when it names no such column, or several.
    pub fn of(
        source: &str,
        column: &str,
        relations: &[RelationName],
        catalog: &dyn Known,
    ) -> Result<Option<End>, String> {
        let unresolved = || format!("{source}.{column}");
        let mut read = relations.iter().filter(|relation| relation.reported_as(source));
        let relation = read.next().ok_or_else(unresolved)?;
        if read.any(|other| other != relation) {
            return Err(unresolved());
        }
        let Some((known, columns)) = catalog.get(relation) else { return Ok(None) };
        let mut columns = columns.iter().filter(|known| known.reported_as(column));
        match (columns.next(), columns.next()) {
            (Some(column), None) => Ok(Some(End { relation: known.clone(), column: column.clone() })),
            _ => Err(unresolved()),
        }
    }

    /// The end that `reference` reads: the column, reported as the reference's, of the one known
    /// relation among `relations` reported as its source. None for a relation unknown to the
    /// catalog, whose gap says it; the engine's text for a reference that resolves to no such
    /// column, or several; and, for one of `folded`, the columns that the engine reaches by
    /// folding case, each with the name that reaches it, never an end but a text that names both
    /// (row `columns_apart_by_case`).
    pub fn of_reference(
        reference: &ColumnReferenceFact,
        relations: &[RelationName],
        catalog: &dyn Known,
        folded: &[(End, Name)],
    ) -> Result<Option<End>, String> {
        let source = reference.source_name.as_deref().unwrap_or_default();
        if reference.confidence != ReferenceConfidence::Resolved || reference.source_kind != SourceKind::Table {
            return Err(format!("{source}.{}", reference.column));
        }
        let parent = End::of(source, &reference.column, relations, catalog)?;
        match parent.as_ref().and_then(|parent| folded.iter().find(|(end, _)| end == parent)) {
            Some((parent, name)) => Err(format!("{name}, which names {parent} only by folding case")),
            None => Ok(parent),
        }
    }

    /// The ends of `columns`, columns of `relation`, in their order.
    pub fn of_columns(relation: &RelationName, columns: &[Name]) -> Vec<End> {
        columns.iter().map(|column| End { relation: relation.clone(), column: column.clone() }).collect()
    }

    /// The spellings of its relation and of its column, by which ends are ordered.
    pub fn key(&self) -> (String, String) {
        (self.relation.to_string(), self.column.to_string())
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hop {
    pub step: usize,
    pub column: Option<Name>,
    pub kind: Kind,
}

impl fmt::Display for Edge {
    /// `<parent> -> <child> <kind>`.
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{} -> {} {}", self.parent, self.child, spelled(&self.kind))
    }
}

impl Edge {
    /// Its ends, the one that a walk comes from first: the child for a walk `upstream`.
    pub fn ends(&self, upstream: bool) -> (&End, &End) {
        if upstream { (&self.child, &self.parent) } else { (&self.parent, &self.child) }
    }

    /// The edge that `found`, a reference that `reach` gives, makes to `child`, the end of the
    /// output column that it reaches, from the end that [`End::of_reference`] gives, of the kind
    /// with which `reach` says that it does, its paths not known yet. None where it makes none, as
    /// where `own`, a target whose own row the query reads (Q4), decides rows; or the gap that it
    /// leaves.
    pub fn of_reaching(
        found: &Reaching,
        reach: &Reach,
        child: &End,
        catalog: &dyn Known,
        own: Option<&RelationName>,
        folded: &[(End, Name)],
    ) -> Result<Option<Edge>, Gap> {
        let gap = |reason, detail| Gap::of(reason, Some(child.column.to_string()), detail);
        let read = End::of_reference(found.reference, &reach.relations, catalog, folded);
        let Some(parent) = read.map_err(|detail| gap(GapReason::UnresolvedReference, detail))? else { return Ok(None) };
        let kind = found.value.map_or(Some(Kind::Rows), |kind| reach.kind(found.index, &parent, kind, catalog));
        let unsaid = "the engine's lineage does not say how its values reach it";
        let kind = kind.ok_or_else(|| gap(GapReason::UnattributedUse, unsaid.to_string()))?;
        let source = found.reference.source_name.as_deref().unwrap_or_default();
        let itself = kind == Kind::Rows && own.is_some_and(|own| own.reported_as(source));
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
        own: Option<&RelationName>,
        folded: &[(End, Name)],
    ) -> (Vec<Edge>, Vec<Gap>, Vec<(ClauseUse<'a>, Edge)>) {
        let (routes, (found, mut gaps)) = (Routes::of(reach, catalog), reach.references(analysis));
        let (mut edges, mut uses) = (Vec::new(), Vec::new());
        for found in found {
            match Edge::of_reaching(&found, reach, &children[found.index], catalog, own, folded) {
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
