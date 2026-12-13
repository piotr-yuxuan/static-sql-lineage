// SPDX-License-Identifier: EUPL-1.2
//! Edges: how a column of a relation that a write reads reaches a column of its target.

use std::fmt;

use polyglot_sql::expressions::JoinKind;
use polyglot_sql::scope::SourceKind;
use polyglot_sql::{ColumnReferenceFact, ColumnUseReferenceFact, QueryAnalysis, ReferenceConfidence, TransformKind};
use serde::Serialize;

use crate::answer::{Gap, GapReason, spelled};
use crate::catalog::Catalog;
use crate::relation::{Name, RelationName};
use crate::write::Reach;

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
        catalog: &Catalog,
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
    /// The edge of `kind` from what `reference` reads to `child`: the column, reported as
    /// the reference's, of the one known relation among `relations` reported as its
    /// source. None for a relation unknown to the catalog, whose gap says it; the
    /// engine's text for a reference that resolves to no such column, or several; and, for
    /// one of `folded`, the columns that the engine reaches by folding case, each with the
    /// name that reaches it, never an edge but a text that names both (row
    /// `columns_apart_by_case`).
    pub fn of_reference(
        reference: &ColumnReferenceFact,
        kind: Kind,
        child: End,
        relations: &[RelationName],
        catalog: &Catalog,
        folded: &[(End, Name)],
    ) -> Result<Option<Edge>, String> {
        let source = reference.source_name.as_deref().unwrap_or_default();
        if reference.confidence != ReferenceConfidence::Resolved || reference.source_kind != SourceKind::Table {
            return Err(format!("{source}.{}", reference.column));
        }
        let edge = |parent| Edge { parent, child, kind, paths: None };
        let parent = End::of(source, &reference.column, relations, catalog)?;
        match parent.as_ref().and_then(|parent| folded.iter().find(|(end, _)| end == parent)) {
            Some((parent, name)) => Err(format!("{name}, which names {parent} only by folding case")),
            None => Ok(parent.map(edge)),
        }
    }

    /// The edges to `children`, the ends of a write's output columns in their order, and
    /// the gaps, from the engine's `analysis` of its query, whose projections `reach`'s
    /// `order` gives for each: each projection's upstream references by their kind, as
    /// `reach` says they reach, and each use's references as `rows` to the output columns
    /// that `reach` places it at, each edge with the paths that `reach` gives its
    /// references; one edge per pair of columns, of the first kind. No `rows` edge comes
    /// from `own`, a target whose own row the query reads (Q4), and no edge from `folded`,
    /// as [`Edge::of_reference`] says. Each use from which it keeps an edge goes to `uses`:
    /// the path of its scope, its expression path, polyglot-sql's, and the edge's parent.
    pub fn of_analysis<'a>(
        analysis: &'a QueryAnalysis,
        reach: &Reach,
        children: &[End],
        catalog: &Catalog,
        own: Option<&RelationName>,
        folded: &[(End, Name)],
        uses: &mut Vec<((String, &'a str), End)>,
    ) -> (Vec<Edge>, Vec<Gap>) {
        let mut gaps = Vec::new();
        // Each reference with its place and, for a projection's, its kind; a use's is rows,
        // with the path of its scope and the offset of its reference.
        let mut found: Vec<_> = (reach.order.iter().enumerate())
            .flat_map(|(place, &at)| {
                let values = analysis.projections[at].upstream.iter();
                values.filter_map(move |reference| {
                    Some((place, reference, Some(Kind::of(reference.path_transform_kind?)?), None, None))
                })
            })
            .collect();
        for use_ in &analysis.column_uses {
            // The engine names the projection that holds a subquery in its path; `scopes` does not.
            let steps = use_.scope_path.split('.').filter(|step| !step.starts_with("expressions["));
            let path = steps.collect::<Vec<_>>().join(".");
            let Some(places) = reach.rows(&path, use_.context) else {
                let detail = format!("{:?} at {}: {}", use_.context, path, use_.expression_sql);
                gaps.push(Gap::of(GapReason::UnattributedUse, None, detail));
                continue;
            };
            let used = places.into_iter().flat_map(|place| use_.references.iter().map(move |used| (place, used)));
            let at = |used: &ColumnUseReferenceFact| Some((path.clone(), used.span.map(|span| span.start)));
            let held = Some((path.clone(), use_.expression_path.as_str()));
            found.extend(used.map(|(place, used)| (place, &used.reference, None, at(used), held.clone())));
        }
        let mut edges = Vec::new();
        for (place, reference, value, used, held) in found {
            let child = &children[place];
            let read = Edge::of_reference(reference, Kind::Rows, child.clone(), &reach.relations, catalog, folded);
            let edge = match read {
                Ok(Some(edge)) => edge,
                Ok(None) => continue,
                Err(detail) => {
                    gaps.push(Gap::of(GapReason::UnresolvedReference, Some(child.column.to_string()), detail));
                    continue;
                }
            };
            let source = reference.source_name.as_deref().unwrap_or_default();
            match value.map_or(Some(Kind::Rows), |kind| reach.kind(place, &edge.parent, kind, catalog)) {
                Some(Kind::Rows) if own.is_some_and(|own| own.reported_as(source)) => {}
                Some(kind) => {
                    uses.extend(held.zip(Some(edge.parent.clone())));
                    let used = used.as_ref().map(|(path, at)| (path.as_str(), *at));
                    let paths = reach.paths(place, &edge.parent, used, catalog);
                    edges.push((Some(place), Edge { kind, paths, ..edge }));
                }
                None => {
                    let detail = "the engine's lineage does not say how its values reach it";
                    gaps.push(Gap::of(GapReason::UnattributedUse, Some(child.column.to_string()), detail));
                }
            }
        }
        (Edge::ordered(edges), gaps)
    }

    /// A write's `edges`, placed by their child's place among the write's output columns,
    /// an edge whose child has no place there being none of the write's: ordered by that
    /// place, then by the parent's spelling and the child's, as protocol 1 orders edges,
    /// then by their kind; the first of each pair of ends, with the paths of all of them,
    /// each once, ordered by their hops' steps, columns and kinds, unknown where those of
    /// one are.
    pub fn ordered(mut edges: Vec<(Option<usize>, Edge)>) -> Vec<Edge> {
        edges.retain(|(place, _)| place.is_some());
        edges.sort_by_cached_key(|(place, Edge { parent, child, kind, .. })| {
            (*place, parent.key(), child.column.to_string(), *kind)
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
