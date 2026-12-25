// SPDX-License-Identifier: EUPL-1.2
//! What is said of one write: its output columns, its edges, its gaps and its refusal.

use std::collections::HashSet;
use std::fmt;

use polyglot_sql::expressions::Expression;
use polyglot_sql::validation::{SchemaValidationOptions, ValidationSchema, validate_with_schema};
use polyglot_sql::{AnalyzeQueryOptions, QueryAnalysis, ValidationError, ValidationSeverity, analyze_query};
use serde::Serialize;

use crate::catalog::Catalog;
use crate::dialect::Dialect;
use crate::edge::{Edge, End, Hop};
use crate::relation::{Name, RelationName, listing, one_line};
use crate::workaround;
use crate::write::{Clause, ClauseUse, Location, Mode, Outputs, Piece, Place, Reach, Sql, Step, Write};

/// The answer to one write.
#[derive(Default, Serialize)]
pub struct Answer {
    /// The write's id.
    pub write: String,
    /// The output columns, when they are all known and the write is not refused.
    pub columns: Option<Vec<Name>>,
    /// Where each output column's expression starts and ends, in the order of the columns,
    /// where the location part places each.
    pub expressions: Option<Vec<(Place, Place)>>,
    /// The steps of its query, in the order of their places; none when it is refused.
    pub steps: Vec<Step>,
    pub edges: Vec<Edge>,
    /// The clauses that hold a use from which an edge comes, in the order of their places.
    pub clauses: Vec<ClauseReads>,
    pub gaps: Vec<Gap>,
    pub refusal: Option<Refusal>,
}

/// A clause that an answer lists: the clause of its write's location part, and the columns of
/// relations that it reads, each the parent of an edge that one of its uses gives; not serialized,
/// those edges.
#[derive(Clone, Serialize)]
pub struct ClauseReads {
    #[serde(flatten)]
    pub clause: Clause,
    pub reads: Vec<End>,
    #[serde(skip)]
    edges: Vec<Edge>,
}

impl fmt::Display for Answer {
    /// The answer, a line for each of its parts: its columns, `-` when they are unknown, none
    /// listed when they are known and none; each step, its kind, its name and its place; each
    /// edge, then each of its paths, a hop its step's name, or its kind and its place, its
    /// column and its kind, or `via: unknown` where they are unknown; each gap; and its
    /// refusal.
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let columns = format!("columns: {}", self.columns.as_ref().map_or_else(|| "-".to_string(), listing));
        let place = |step: &Step| spelled(&step.place);
        let steps = self
            .steps
            .iter()
            .map(|step| format!("step: {} {} {}", spelled(&step.kind), spelled(&step.name), place(step)));
        let hop = |hop: &Hop| {
            let step = &self.steps[hop.step];
            let named =
                step.name.as_ref().map_or_else(|| format!("{}@{}", spelled(&step.kind), place(step)), Name::to_string);
            format!("{named}.{} {}", spelled(&hop.column), spelled(&hop.kind))
        };
        let edges = self.edges.iter().flat_map(|edge| {
            let paths = edge.paths.iter().flatten().map(|path| format!("via: {}", listing(path.iter().map(hop))));
            let unknown = edge.paths.is_none().then_some("via: unknown".to_string());
            std::iter::once(format!("edge: {edge}")).chain(paths).chain(unknown)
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

    /// The gap of each of `relations` whose columns `catalog` does not know, as nothing gives
    /// them, or as the statements that do differ.
    fn unknown<'a>(
        relations: impl IntoIterator<Item = &'a RelationName>,
        catalog: &Catalog,
    ) -> impl Iterator<Item = Gap> {
        relations.into_iter().filter(|relation| catalog.get(relation).is_none()).map(|relation| {
            let detail = match catalog.named(relation) {
                Some(_) => "the statements that give its columns differ",
                None => "unknown to the catalog",
            };
            Gap { relation: Some(relation.to_string()), ..Gap::of(GapReason::UnknownRelation, None, detail) }
        })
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

impl Refusal {
    /// A refusal for `reason`.
    pub fn of(reason: RefusalReason, detail: impl Into<String>) -> Refusal {
        Refusal { reason, detail: detail.into() }
    }

    /// The refusal of `query`, a write's, as the engine's check of it, `checked`, finds it invalid;
    /// none where it does not. A relation that nobody describes, `E200`, and a column that a
    /// relation lacks, `E201`, are gaps, which their references give, but in a write that holds a
    /// derived table's column list.
    pub fn invalid(checked: &[ValidationError], query: &Expression) -> Option<Refusal> {
        let errors: Vec<String> = (checked.iter())
            .filter(|error| error.severity == ValidationSeverity::Error && !["E200", "E201"].contains(&&*error.code))
            .map(|error| error.message.clone())
            .chain(workaround::unlisted(checked, query))
            .collect();
        (!errors.is_empty()).then(|| Refusal::of(RefusalReason::Invalid, errors.join("; ")))
    }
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
    /// The answer to `write` against `catalog` as it stands just before it, `full` or not: only
    /// then with its steps, the paths of its edges, its clauses and its expressions.
    pub fn of(write: &Write, catalog: &Catalog, dialect: Dialect, full: bool) -> Answer {
        let answer = Answer { write: write.id.clone(), ..Answer::default() };
        let (found, pieces) = match write.pieces(catalog, dialect) {
            Ok(read) => read,
            Err(refusal) => return answer.refused(refusal),
        };
        tracing::debug!(pieces = pieces.len(), "read");
        let (target, location) = (&write.target, full.then(|| Location::of(&write.sql, dialect)));
        let location = location.as_ref();
        let mut answers = pieces.iter().map(|piece| Answer::of_piece(write, &found, piece, catalog, dialect, location));
        if write.mode == Mode::Replace {
            let answer = answers.next().expect("a replace write is one piece");
            return answer.by_list(write, &found, &pieces[0], catalog, dialect, location).told();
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
        let (ends, gaps) = (End::of_columns(target, &columns), Gap::unknown([&found], catalog).chain(lacked).collect());
        let answer = Answer { columns: known.map(|_| columns), ..answer };
        answer.merged(answers, &ends, gaps).told()
    }

    /// This answer to a whole write, its clauses without the edges that their uses give, many times
    /// what they read: no other piece's answer is to be merged with it.
    pub fn told(mut self) -> Answer {
        self.clauses.iter_mut().for_each(|listed| listed.edges = Vec::new());
        self
    }

    /// This answer, to `piece`, the query of the replace write `write`, whose statement names its
    /// target `found`; or, where a `*` leaves its output columns unknown, that with the edges that
    /// the list of its target's columns in `catalog` tells. They are told of a query that reads
    /// one relation alone, which nobody describes, and that gives the list, neither more nor less,
    /// when that relation has the columns that [`Write::taken_by_star`] finds. The gaps stay, and the
    /// output columns are still unknown.
    pub fn by_list(
        self,
        write: &Write,
        found: &RelationName,
        piece: &Piece,
        catalog: &Catalog,
        dialect: Dialect,
        location: Option<&Location>,
    ) -> Answer {
        let unknown = (&self.columns, &self.refusal, &piece.columns, &write.reads[..]);
        let (None, None, None, [relation]) = unknown else { return self };
        let given = || {
            let (_, listed) = catalog.get(&write.target).filter(|_| catalog.named(relation).is_none())?;
            let columns = write.taken_by_star(&piece.text, relation, listed, dialect)?;
            let given = Answer::of_piece(write, found, piece, &Catalog::alone(relation, columns)?, dialect, location);
            (given.columns.as_deref() == Some(listed)).then_some(given)
        };
        match given() {
            Some(given) => Answer { columns: None, expressions: None, gaps: self.gaps, ..given },
            None => self,
        }
    }

    /// This answer, a contribute write's, with the edges, the gaps, the steps and the clauses
    /// of its pieces' `answers`, answered in turn, and its own `gaps`: each hop's step, one of its
    /// piece's, mapped onto the merged steps, and the edges ordered by `ends`, those of the
    /// target's columns, one per pair of columns, of the first kind; or the first refused
    /// piece's answer, the pieces after it not answered.
    pub fn merged(self, answers: impl Iterator<Item = Answer>, ends: &[End], mut gaps: Vec<Gap>) -> Answer {
        let (mut pieces, mut clauses) = (Vec::new(), Vec::new());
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
            clauses.extend(piece.clauses);
        }
        Answer { steps, edges: Edge::ordered(edges), clauses, ..self }.ended(gaps)
    }

    /// The answer to `piece`, one of `write`'s, whose target the statement names `found`,
    /// against `catalog`: its output columns, or its target's columns onto which they map, its
    /// edges and its gaps, or its refusal; with its steps, its edges' paths, its clauses and its
    /// expressions where `location` gives the write's location part.
    pub fn of_piece(
        write: &Write,
        found: &RelationName,
        piece: &Piece,
        catalog: &Catalog,
        dialect: Dialect,
        location: Option<&Location>,
    ) -> Answer {
        let answer = Answer { write: write.id.clone(), ..Answer::default() };
        let query = match Write::query(&piece.text, dialect) {
            Ok(query) => query,
            Err(refusal) => return answer.refused(refusal),
        };
        let tree = piece.tree.as_ref().map(|tree| (write.sql.as_str(), tree));
        let sql = Sql::of(&piece.text, catalog, dialect, &write.defaults);
        let reach = Reach::of(&sql, &query, tree, location.is_some());
        let answer = Answer { steps: reach.steps.clone().unwrap_or_default(), ..answer };
        let relations = &reach.relations;
        let lacked = workaround::keys_a_side_lacks(&query, &sql);
        let mut gaps: Vec<Gap> = Gap::unknown(relations, catalog).chain(lacked).collect();
        let schema = catalog.schema(relations);
        let checked = Answer::checked(&piece.text, &schema, &query, &sql);
        gaps.extend(workaround::unread_functions(tree.unwrap_or((piece.text.as_str(), &query)), dialect));
        let (keys, natural) = (workaround::folded_keys(&query, &sql), workaround::folded_natural(&query, &sql));
        let through = workaround::folded_through_pivots(&query, &sql);
        let folded = [workaround::folded(&checked, &query, &sql), keys, natural, through].concat();
        if let Some(refusal) = Refusal::invalid(&checked, &query) {
            return answer.refused(refusal);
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
        let (analysis, order) = match Answer::analyzed(piece, &query, &sql, relations, &schema, &outputs) {
            Ok(analyzed) => analyzed,
            Err(untraced) => {
                gaps.extend(untraced);
                return answer.ended(gaps);
            }
        };
        gaps.extend(workaround::wildcard_arguments(&query, &analysis, &piece.text));
        gaps.extend(workaround::dropped_through_pivots(&checked, &query, &sql, &analysis, &order, &outputs));
        let children = End::of_columns(&write.target, &outputs);
        let reach = reach.with_outputs(&piece.text, &query, &order, &schema, dialect);
        let own = piece.own.then_some(found);
        let (edges, found, uses) = Edge::of_analysis(&analysis, &reach, &children, catalog, own, &folded);
        gaps.extend(found);
        Answer { edges, ..answer }.with_location(location, piece, &query, &reach, uses).ended(gaps)
    }

    /// What the engine's check of `text`, a piece's, whose query is `query`, against `schema`, that of
    /// its relations, says of it, but for the columns of a table function, which it does not know.
    pub fn checked(text: &str, schema: &ValidationSchema, query: &Expression, sql: &Sql) -> Vec<ValidationError> {
        let (text, options) = (sql.dialect.polyglot_text(text), SchemaValidationOptions::default());
        let checked = tracing::trace_span!("validate_with_schema")
            .in_scope(|| validate_with_schema(&text, sql.dialect.polyglot(), schema, &options));
        workaround::without_function_columns(checked.errors, query, sql)
    }

    /// The engine's analysis of `piece`, whose query, `query`, reads `relations`, against `schema`,
    /// that of the known ones, with the place of
    /// the projection that gives each of `outputs`, its output columns; or the gaps that say why
    /// there is none: those of a query that the engine misreads, which is not analyzed, its columns
    /// kept, or that of an analysis that fails.
    pub fn analyzed(
        piece: &Piece,
        query: &Expression,
        sql: &Sql,
        relations: &[RelationName],
        schema: &ValidationSchema,
        outputs: &[Name],
    ) -> Result<(QueryAnalysis, Vec<usize>), Vec<Gap>> {
        let known: Vec<_> = relations.iter().filter(|relation| sql.catalog.get(relation).is_some()).collect();
        let misread: Vec<Gap> = workaround::ambiguous_relations(&known)
            .chain(workaround::taken_for_ctes(query, sql))
            .chain(workaround::unread_pivots(query))
            .chain(workaround::misnamed_pivots(query))
            .chain(workaround::listed_tables(query))
            .chain(workaround::folded_pivot_columns(query, sql))
            .collect();
        if !misread.is_empty() {
            return Err(misread);
        }
        let (text, dialect) = (sql.dialect.polyglot_text(&piece.text), sql.dialect);
        let options =
            AnalyzeQueryOptions { dialect: dialect.polyglot(), schema: Some(schema.clone()), complexity_guard: None };
        let failed = |detail: String| vec![Gap::of(GapReason::AnalysisFailed, None, detail)];
        let analysis = tracing::trace_span!("analyze_query").in_scope(|| analyze_query(&text, options));
        let analysis = analysis.map_err(|error| failed(error.to_string()))?;
        let order = workaround::unswapped(Answer::order(outputs, piece, &analysis), piece, sql, query, &analysis);
        let order = workaround::unswapped_by_derived_tables(order, query, dialect);
        let order = workaround::order_without_cte_lists(order, query, dialect);
        Ok((analysis, order.ok_or_else(|| failed("the analysis names other output columns".to_string()))?))
    }

    /// This answer, to `piece`, whose query is `query`, with what `location`, its write's location
    /// part, tells where it is given: where its output columns' expressions start and end, where they are as many as
    /// its columns; and, for each of `uses`, a use and an edge that it gives, the clause that
    /// [`Reach::clause`] finds, `reach` being the piece's, with that edge.
    pub fn with_location(
        self,
        location: Option<&Location>,
        piece: &Piece,
        query: &Expression,
        reach: &Reach,
        uses: Vec<(ClauseUse, Edge)>,
    ) -> Answer {
        let Some(location) = location else { return self };
        let clause = |(used, edge)| {
            let clause = location.clauses[reach.clause(&used, location, piece.index)?].clone();
            Some(ClauseReads { clause, reads: Vec::new(), edges: vec![edge] })
        };
        let count = self.columns.as_ref().map(Vec::len);
        let expressions = location.expressions(piece.tree.as_ref().unwrap_or(query));
        let expressions = expressions.filter(|expressions| Some(expressions.len()) == count);
        Answer { clauses: uses.into_iter().filter_map(clause).collect(), expressions, ..self }
    }

    /// The index of the projection of `analysis` that names each of `outputs`, a piece's
    /// output columns: the one at its index, else as `workaround::reordered` finds it; for a
    /// piece whose outputs map by position, the one at its index. None where the analysis
    /// has more or fewer projections, or one names no projection.
    pub fn order(outputs: &[Name], piece: &Piece, analysis: &QueryAnalysis) -> Option<Vec<usize>> {
        let projections = &analysis.projections;
        let found = (outputs.iter().enumerate()).map(|(index, output)| {
            let named = || projections[index].name.as_deref().is_some_and(|name| output.reported_as(name));
            if piece.columns.is_some() || named() { Some(index) } else { workaround::reordered(projections, output) }
        });
        (projections.len() == outputs.len()).then_some(found).and_then(Iterator::collect)
    }

    /// The answer that `answered` makes to the write `id`, logged: its mode, `mode`, unless it is
    /// refused, its numbers of edges and of gaps, and whether it is refused.
    #[tracing::instrument(level = "debug", name = "answer", skip_all, fields(id = %id))]
    pub fn logged(id: &str, mode: Option<Mode>, answered: impl FnOnce() -> Answer) -> Answer {
        let answer = answered();
        let (edges, gaps, refused) = (answer.edges.len(), answer.gaps.len(), answer.refusal.is_some());
        let replaces = mode.filter(|_| !refused).map(|mode| mode == Mode::Replace);
        tracing::debug!(replaces, edges, gaps, refused, "answered");
        answer
    }

    /// The answer to the write `id`, which is refused as it is read.
    pub fn unread(id: String, refusal: Refusal) -> Answer {
        let answer = Answer { write: id.clone(), ..Answer::default() };
        Answer::logged(&id, None, || answer.refused(refusal))
    }

    /// This answer refused, with nothing traced.
    fn refused(self, refusal: Refusal) -> Answer {
        Answer { write: self.write, refusal: Some(refusal), ..Answer::default() }
    }

    /// This answer with `gaps`, in their order, each once; and its clauses in the order of
    /// their places, each once with the edges of all its uses whose ends are those of one of its
    /// edges, and their parents as what it reads, ordered as edges' parents are, each once, a
    /// clause that reads none left out.
    fn ended(mut self, mut gaps: Vec<Gap>) -> Answer {
        gaps.sort();
        gaps.dedup();
        self.gaps = gaps;
        self.clauses.sort_by_key(|listed| listed.clause.place);
        let ends: HashSet<(&End, &End)> = self.edges.iter().map(|edge| (&edge.parent, &edge.child)).collect();
        let alike = self.clauses.chunk_by(|one, other| one.clause.place == other.clause.place).map(|alike| {
            let edges = alike.iter().flat_map(|listed| listed.edges.clone());
            let edges: Vec<Edge> = edges.filter(|edge| ends.contains(&(&edge.parent, &edge.child))).collect();
            let mut reads: Vec<End> = edges.iter().map(|edge| edge.parent.clone()).collect();
            reads.sort_by_cached_key(End::key);
            reads.dedup();
            ClauseReads { reads, edges, clause: alike[0].clause.clone() }
        });
        self.clauses = alike.filter(|listed| !listed.reads.is_empty()).collect();
        self
    }
}

/// The text of `value`, a part of an answer, as protocol 1 spells it; `-` for none.
pub fn spelled(value: &impl Serialize) -> String {
    let value = serde_json::to_value(value).expect("a part of an answer serializes");
    value.as_str().unwrap_or("-").to_string()
}
