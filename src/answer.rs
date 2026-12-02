// SPDX-License-Identifier: EUPL-1.2
//! What is said of one write: its output columns, its edges, its gaps and its refusal.

use std::fmt;

use polyglot_sql::expressions::{Expression, Function};
use polyglot_sql::traversal::ExpressionWalk;
use polyglot_sql::validation::{SchemaValidationOptions, validate_with_schema};
use polyglot_sql::{AnalyzeQueryOptions, QueryAnalysis, ValidationSeverity, analyze_query};
use serde::Serialize;

use crate::catalog::Catalog;
use crate::dialect::Dialect;
use crate::edge::{Edge, End, Hop};
use crate::relation::{Name, RelationName, listing, one_line};
use crate::workaround;
use crate::write::{Outputs, Piece, Reach, Sql, Step, Write};

/// The answer to one write.
#[derive(Default, Serialize)]
pub struct Answer {
    /// The write's id.
    pub write: String,
    /// The output columns, when they are all known and the write is not refused.
    pub columns: Option<Vec<Name>>,
    /// The steps of its query, in the order of their places; none when it is refused.
    pub steps: Vec<Step>,
    pub edges: Vec<Edge>,
    pub gaps: Vec<Gap>,
    pub refusal: Option<Refusal>,
}

impl fmt::Display for Answer {
    /// The answer, a line for each of its parts: its columns, `-` when they are unknown, none
    /// listed when they are known and none; each step, its kind, its name and its place; each
    /// edge, then each of its paths, a hop its step's name, or its kind and its place, its
    /// column and its kind; each gap; and its refusal.
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let columns = format!("columns: {}", self.columns.as_ref().map_or_else(|| "-".to_string(), listing));
        let place = |step: &Step| spelled(&step.place);
        let steps =
            self.steps.iter().map(|step| format!("step: {} {} {}", step.kind, spelled(&step.name), place(step)));
        let hop = |hop: &Hop| {
            let step = &self.steps[hop.step];
            let named = step.name.as_ref().map_or_else(|| format!("{}@{}", step.kind, place(step)), Name::to_string);
            format!("{named}.{} {}", spelled(&hop.column), spelled(&hop.kind))
        };
        let edges = self.edges.iter().flat_map(|edge| {
            let paths = edge.paths.iter().flatten().map(|path| format!("via: {}", listing(path.iter().map(hop))));
            std::iter::once(format!("edge: {edge}")).chain(paths)
        });
        let gaps = self.gaps.iter().map(|gap| format!("gap: {gap}"));
        let refusal = self.refusal.iter().map(|refusal| format!("refused: {refusal}"));
        let lines = std::iter::once(columns).chain(steps).chain(edges).chain(gaps).chain(refusal);
        formatter.write_str(&lines.collect::<Vec<_>>().join("\n"))
    }
}

/// A place where an edge may be missing, and why.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Gap {
    pub reason: GapReason,
    /// The relation it concerns, or the table function that an `unknown_relation` gap names, as
    /// the write's SQL spells it.
    pub relation: Option<String>,
    /// The output column it concerns, as the write's SQL spells it.
    pub column: Option<String>,
    detail: String,
}

impl Gap {
    /// A gap of `reason` that concerns no relation, and the output column `column`, if any.
    pub fn of(reason: GapReason, column: Option<String>, detail: impl Into<String>) -> Gap {
        Gap { reason, relation: None, column, detail: detail.into() }
    }

    /// The gap of `relation`, which the catalog does not know.
    fn unknown(relation: &RelationName) -> Gap {
        Gap {
            relation: Some(relation.to_string()),
            ..Gap::of(GapReason::UnknownRelation, None, "unknown to the catalog")
        }
    }
}

impl fmt::Display for Gap {
    /// Its reason, its relation and its output column, `-` for none.
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let (reason, relation, column) = (spelled(&self.reason), spelled(&self.relation), spelled(&self.column));
        write!(formatter, "{reason} {relation} {column}")
    }
}

/// Why an edge may be missing; in the order of their names, by which gaps are ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GapReason {
    AmbiguousRelation,
    AnalysisFailed,
    UnattributedUse,
    UnknownRelation,
    UnresolvedReference,
    Wildcard,
}

/// Why nothing of a write is traced.
#[derive(Debug, Serialize)]
pub struct Refusal {
    pub reason: RefusalReason,
    pub detail: String,
}

impl fmt::Display for Refusal {
    /// Its reason, then its detail on one line.
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{} {}", spelled(&self.reason), one_line(&self.detail))
    }
}

/// The reasons of a refusal.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalReason {
    Unparsed,
    NotAQuery,
    OtherTarget,
    Invalid,
    UnnamedColumn,
    DuplicateColumn,
}

impl Answer {
    /// The answer to `write`, whose target is `target`, against `catalog` as it stands just
    /// before it, and whether the write replaces its target, as one may that does not
    /// parse.
    pub fn of(
        write: &Write,
        target: &RelationName,
        catalog: &Catalog,
        dialect: Dialect,
        defaults: &[Name],
    ) -> (Answer, bool) {
        let answer = Answer { write: write.id.clone(), ..Answer::default() };
        let (found, replaces, pieces) = match write.pieces(target, catalog, dialect, defaults) {
            Ok(read) => read,
            Err(refusal) => {
                let replaces = matches!(refusal.reason, RefusalReason::Unparsed);
                return (answer.refused(refusal), replaces);
            }
        };
        tracing::debug!(pieces = pieces.len(), "read");
        let mut answers =
            pieces.iter().map(|piece| Answer::of_piece(write, target, &found, piece, catalog, dialect, defaults));
        if replaces {
            return (answers.next().expect("a replace write is one piece"), true);
        }
        // A contribute write's columns are its target's that its pieces map onto, or, the
        // target unknown, a gap for it and those that the statement names.
        let known = catalog.get(target).map(|(_, columns)| columns);
        let columns = Piece::target_columns(&pieces, known);
        // A column that the pieces name and the target lacks is a gap.
        let named = Piece::target_columns(&pieces, None);
        let lacked = named.iter().filter(|column| !columns.contains(column)).map(|column| {
            Gap::of(GapReason::UnresolvedReference, Some(column.to_string()), format!("{found} has no column {column}"))
        });
        let (ends, gaps) = (End::of_columns(target, &columns), known.is_none().then(|| Gap::unknown(&found)));
        let gaps = gaps.into_iter().chain(lacked).collect();
        let answer = Answer { columns: known.map(|_| columns), ..answer };
        (answer.merged(answers, &ends, gaps), false)
    }

    /// This answer, a contribute write's, with the edges, the gaps and the steps of its
    /// pieces' `answers`, answered in turn, and its own `gaps`: each hop's step, one of its
    /// piece's, mapped onto the merged steps, and the edges ordered by `ends`, those of the
    /// target's columns, one per pair of columns, of the first kind; or the first refused
    /// piece's answer, the pieces after it not answered.
    pub fn merged(self, answers: impl Iterator<Item = Answer>, ends: &[End], mut gaps: Vec<Gap>) -> Answer {
        let mut pieces = Vec::new();
        for answer in answers {
            if answer.refusal.is_some() {
                return answer;
            }
            pieces.push(answer);
        }
        let steps = Step::merged(pieces.iter().flat_map(|piece| piece.steps.clone()).collect());
        let mut edges = Vec::new();
        for mut piece in pieces {
            for hop in piece.edges.iter_mut().flat_map(|edge| edge.paths.iter_mut().flatten().flatten()) {
                hop.step =
                    steps.iter().position(|step| *step == piece.steps[hop.step]).expect("a step of a piece is merged");
            }
            edges.extend(piece.edges.into_iter().map(|edge| (ends.iter().position(|end| *end == edge.child), edge)));
            gaps.extend(piece.gaps);
        }
        Answer { steps, edges: Edge::ordered(edges), ..self }.ended(gaps)
    }

    /// The answer to `piece`, one of `write`'s, whose target is `target`, which the statement
    /// names `found`, against `catalog`: its output columns, or its target's columns onto which
    /// they map, its edges and its gaps, or its refusal.
    pub fn of_piece(
        write: &Write,
        target: &RelationName,
        found: &RelationName,
        piece: &Piece,
        catalog: &Catalog,
        dialect: Dialect,
        defaults: &[Name],
    ) -> Answer {
        let answer = Answer { write: write.id.clone(), ..Answer::default() };
        let query = match Write::query(&piece.text, dialect) {
            Ok(query) => query,
            Err(refusal) => return answer.refused(refusal),
        };
        let tree = piece.tree.as_ref().map(|tree| (write.sql.as_str(), tree));
        let sql = Sql::of(&piece.text, catalog, dialect, defaults);
        let reach = Reach::of(&sql, &query, tree);
        let answer = Answer { steps: reach.steps.clone(), ..answer };
        let relations = &reach.relations;
        let (known, unknown): (Vec<_>, Vec<_>) = relations.iter().partition(|relation| catalog.get(relation).is_some());
        let lacked = workaround::keys_a_side_lacks(&query, &sql);
        let mut gaps: Vec<Gap> = unknown.into_iter().map(Gap::unknown).chain(lacked).collect();
        let schema = catalog.schema(relations);
        let text = dialect.polyglot_text(&piece.text);
        let checked = tracing::trace_span!("validate_with_schema")
            .in_scope(|| validate_with_schema(&text, dialect.polyglot(), &schema, &SchemaValidationOptions::default()));
        let checked = workaround::without_function_columns(checked.errors, &query, &sql);
        gaps.extend(workaround::unread_functions(tree.unwrap_or((piece.text.as_str(), &query)), dialect));
        let (keys, natural) = (workaround::folded_keys(&query, &sql), workaround::folded_natural(&query, &sql));
        let through = workaround::folded_through_pivots(&query, &sql);
        let folded = [workaround::folded(&checked, &query, &sql), keys, natural, through].concat();
        let unlisted = workaround::unlisted(&checked, &query);
        // A column that a relation lacks, `E201`, is a gap, which its reference gives, but in a
        // write that holds a derived table's column list.
        let errors: Vec<String> = (checked.iter())
            .filter(|error| error.severity == ValidationSeverity::Error && !["E200", "E201"].contains(&&*error.code))
            .map(|error| error.message.clone())
            .chain(unlisted)
            .collect();
        if !errors.is_empty() {
            return answer.refused(Refusal { reason: RefusalReason::Invalid, detail: errors.join("; ") });
        }
        let outputs = match Write::outputs(&sql, &query, piece.columns.as_deref()) {
            Ok(Outputs::Named(outputs)) => outputs,
            Ok(Outputs::Unknown(relation)) => {
                gaps.push(Gap { relation, ..Gap::of(GapReason::Wildcard, None, "the columns of a * are unknown") });
                return answer.ended(gaps);
            }
            Err(refusal) => return answer.refused(refusal),
        };
        let answer = Answer { columns: Some(outputs.clone()), ..answer };
        let untraced: Vec<Gap> = (known.iter().enumerate())
            .flat_map(|(at, one)| {
                known[at + 1..].iter().filter(|other| one.alike(other)).map(move |other| (one, other))
            })
            .map(|(one, other)| Gap::of(GapReason::AmbiguousRelation, None, format!("{one} and {other}")))
            .chain(workaround::taken_for_ctes(&query, &sql))
            // A write whose pivot the engine misreads is not traced, its columns kept.
            .chain(workaround::unread_pivots(&query))
            .chain(workaround::misnamed_pivots(&query))
            .chain(workaround::listed_tables(&query))
            .chain(workaround::folded_pivot_columns(&query, &sql))
            .collect();
        if !untraced.is_empty() {
            return answer.ended(gaps.into_iter().chain(untraced).collect());
        }
        let options =
            AnalyzeQueryOptions { dialect: dialect.polyglot(), schema: Some(schema.clone()), complexity_guard: None };
        // The projection that names each output column: the one at its place, else the only
        // one that does, as the engine orders a `*` over a join as DuckDB does; for a piece
        // whose outputs map by position, the one at its place.
        let order = |analysis: &QueryAnalysis| -> Option<Vec<usize>> {
            let projections = &analysis.projections;
            let found = (outputs.iter().enumerate()).map(|(place, output)| {
                let named = |at: &usize| projections[*at].name.as_deref().is_some_and(|name| output.reported_as(name));
                let mut others = (0..projections.len()).filter(named);
                match (piece.columns.is_some() || named(&place), others.next(), others.next()) {
                    (true, ..) => Some(place),
                    (false, Some(at), None) => Some(at),
                    _ => None,
                }
            });
            (projections.len() == outputs.len()).then_some(found).and_then(Iterator::collect)
        };
        let analysis = match tracing::trace_span!("analyze_query").in_scope(|| analyze_query(&text, options)) {
            Ok(analysis) => analysis,
            Err(error) => {
                gaps.push(Gap::of(GapReason::AnalysisFailed, None, error.to_string()));
                return answer.ended(gaps);
            }
        };
        let order = workaround::unswapped(order(&analysis), piece, &sql, &query, &analysis);
        let order = workaround::unswapped_by_derived_tables(order, &query, dialect);
        let Some(order) = workaround::order_without_cte_lists(order, &query, dialect) else {
            gaps.push(Gap::of(GapReason::AnalysisFailed, None, "the analysis names other output columns"));
            return answer.ended(gaps);
        };
        // polyglot gives a `*` as a function's argument no upstream (#556), but where the
        // function of `*` alone is a column of the outermost select list, as Snowflake's
        // `object_construct(*)`, and its projection reads the columns that the `*` reads, or
        // one of a CTE's that it traces; `count(*)` holds no `*`.
        let starred = |node: &&Expression| matches!(node, Expression::Function(function) if function.args.iter().any(|arg| matches!(arg, Expression::Star(_))));
        let list = query.as_select().map_or(&[][..], |select| &select.expressions[..]);
        let traced = |&(at, item): &(usize, &Expression)| {
            star_alone(item).is_some()
                && !list[..at].iter().any(|before| matches!(before, Expression::Star(_)))
                && analysis.projections.get(at).is_some_and(|projection| !projection.upstream.is_empty())
        };
        let counted =
            list.iter().enumerate().filter(traced).count() + workaround::traced_in_ctes(&query, &analysis, &piece.text);
        if query.dfs().filter(starred).count() > counted {
            gaps.push(Gap::of(GapReason::Wildcard, None, "the engine does not trace a * as a function's argument"));
        }
        gaps.extend(workaround::dropped_through_pivots(&checked, &query, &sql, &analysis, &order, &outputs));
        let children = End::of_columns(target, &outputs);
        let reach = reach.with_lineage(&piece.text, write.paths.then_some(&query), &order, &schema, dialect);
        let own = piece.own.then_some(found);
        let (edges, found) = Edge::of_analysis(&analysis, &reach, &children, catalog, own, &folded);
        gaps.extend(found);
        Answer { edges, ..answer }.ended(gaps)
    }

    /// This answer refused, with nothing traced.
    fn refused(self, refusal: Refusal) -> Answer {
        Answer { write: self.write, refusal: Some(refusal), ..Answer::default() }
    }

    /// This answer with `gaps`, in their order, each once.
    fn ended(mut self, mut gaps: Vec<Gap>) -> Answer {
        gaps.sort();
        gaps.dedup();
        self.gaps = gaps;
        self
    }
}

/// The function of `item`, an item of a select list, where it is a function of `*` alone,
/// aliased, as `hash(*) as h`.
pub fn star_alone(item: &Expression) -> Option<&Function> {
    let Expression::Alias(alias) = item else { return None };
    let Expression::Function(function) = &alias.this else { return None };
    matches!(function.args.as_slice(), [Expression::Star(_)]).then_some(function)
}

/// The text of `value`, a part of an answer, as protocol 1 spells it; `-` for none.
pub fn spelled(value: &impl Serialize) -> String {
    let value = serde_json::to_value(value).expect("a part of an answer serialises");
    value.as_str().unwrap_or("-").to_string()
}
