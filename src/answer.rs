// SPDX-License-Identifier: EUPL-1.2
//! What is said of one write: its output columns, its edges, its gaps and its refusal.

use std::fmt;

use polyglot_sql::expressions::Expression;
use polyglot_sql::validation::{SchemaValidationOptions, validate_with_schema};
use polyglot_sql::{AnalyzeQueryOptions, QueryAnalysis, Token, ValidationSeverity, analyze_query};
use serde::Serialize;

use crate::catalog::Catalog;
use crate::dialect::Dialect;
use crate::edge::{Edge, End, Hop};
use crate::relation::{Name, RelationName, listing, one_line};
use crate::workaround;
use crate::write::{Outputs, Piece, Place, Reach, Sql, Step, Write};

/// The head of a use's expression path, polyglot-sql's, and the words of the clause that it
/// names, `:` between them, for each head but a join's.
const HEADS: &str = "where_clause:WHERE,group_by:GROUP BY,having:HAVING,qualify:QUALIFY,order_by:ORDER BY,\
                     from:FROM,lateral_views:FROM,expressions:SELECT,distinct_on:SELECT";

/// The answer to one write.
#[derive(Default, Serialize)]
pub struct Answer {
    /// The write's id.
    pub write: String,
    /// The output columns, when they are all known and the write is not refused.
    pub columns: Option<Vec<Name>>,
    /// Where each output column's expression starts and ends, in the order of the columns,
    /// where the location part places each.
    pub expressions: Option<Vec<(String, String)>>,
    /// The steps of its query, in the order of their places; none when it is refused.
    pub steps: Vec<Step>,
    pub edges: Vec<Edge>,
    /// The clauses that hold a use from which an edge comes, in the order of their places.
    pub clauses: Vec<Clause>,
    pub gaps: Vec<Gap>,
    pub refusal: Option<Refusal>,
}

/// A clause of a write, as its location part places it: its words, as `outline` names a
/// clause; the places of its first and its last character; and the columns of relations that
/// it reads, each the parent of an edge that one of its uses gives. Not serialized: the edges
/// that its uses give; the offsets in its statement of its first and its last character, and
/// of the first character of the text that holds it, the statement's or that inside the
/// parentheses of a query.
#[derive(Clone, Serialize)]
pub struct Clause {
    pub keyword: String,
    pub place: String,
    pub end: String,
    pub reads: Vec<End>,
    #[serde(skip)]
    pub edges: Vec<Edge>,
    #[serde(skip)]
    pub first: usize,
    #[serde(skip)]
    pub last: usize,
    #[serde(skip)]
    pub within: usize,
}

impl Clause {
    /// Whether the clause's text holds the offset `at`, after its first character.
    pub fn holds(&self, at: usize) -> bool {
        self.first < at && at <= self.last
    }

    /// The first clause but `INTO`, `WITH`, `ORDER BY` and `LIMIT` of the outermost query among
    /// `clauses`, a location part in the order of their places: of the statement's text where it
    /// has such a clause, else the first that no `WITH` holds, as that of a query in parentheses
    /// past the CTEs of a `WITH`, which [`Write::trimmed`] ends before them, and before the
    /// subqueries of its `ORDER BY`, `LIMIT`, `OFFSET` or `FETCH`.
    pub fn outermost(clauses: &[Clause]) -> Option<&Clause> {
        let mut opening =
            clauses.iter().filter(|clause| !["INTO", "WITH", "ORDER BY", "LIMIT"].contains(&clause.keyword.as_str()));
        let ctes = |at: usize| clauses.iter().any(|other| other.keyword == "WITH" && other.holds(at));
        opening.clone().find(|clause| clause.within == 0).or_else(|| opening.find(|clause| !ctes(clause.first)))
    }

    /// The indices among `tokens`, its statement's, of the clause's first token and of the token
    /// after its last.
    pub fn tokens(&self, tokens: &[Token]) -> (usize, usize) {
        let opened = tokens.partition_point(|token| token.span.start < self.first);
        (opened, tokens.partition_point(|token| token.span.start <= self.last))
    }

    /// The indices of `clauses`, a location part in the order of their places, of the text that
    /// holds this clause, from this clause on.
    pub fn onwards(&self, clauses: &[Clause]) -> impl Iterator<Item = usize> + Clone {
        (0..clauses.len()).filter(|&at| clauses[at].within == self.within && clauses[at].first >= self.first)
    }

    /// The clause among `clauses`, a location part, that `head`, the head of a use's expression
    /// path, polyglot-sql's, names among those that [`Clause::onwards`] gives, in the piece at
    /// `piece` among its statement's: the clause whose words [`HEADS`] gives; for a `WHERE` that
    /// they lack, a `MERGE`'s `ON` for its first piece, its `WHEN` at the piece's index for the
    /// others; else a join's, as [`Clause::by_join`] finds it.
    pub fn by_head(&self, clauses: &[Clause], head: &str, piece: usize) -> Option<usize> {
        let name = head.split(['.', '[']).next().unwrap_or(head);
        let keyword = HEADS.split(',').find_map(|pair| pair.strip_prefix(name)?.strip_prefix(':'));
        let merged =
            self.onwards(clauses).filter(|&at| ["ON", "WHEN"].contains(&clauses[at].keyword.as_str())).nth(piece);
        let found = self.onwards(clauses).find(|&at| Some(clauses[at].keyword.as_str()) == keyword);
        found.or(merged.filter(|_| keyword == Some("WHERE"))).or_else(|| self.by_join(clauses, head))
    }

    /// The clause among `clauses`, a location part, that `head`, a use's expression path from
    /// `joins[<n>]` on, polyglot-sql's, names among those that [`Clause::onwards`] gives: the n-th
    /// join, or the clause after it where the path goes on through its `ON` or `USING`.
    pub fn by_join(&self, clauses: &[Clause], head: &str) -> Option<usize> {
        let (index, rest) = head.strip_prefix("joins[")?.split_once(']')?;
        let mut joins = self
            .onwards(clauses)
            .filter(|&at| ["JOIN", "APPLY"].iter().any(|word| clauses[at].keyword.ends_with(word)));
        let at = joins.nth(index.parse().ok()?)?;
        let on = usize::from(rest.starts_with(".on") || rest.starts_with(".using"));
        self.onwards(clauses).skip_while(|&other| other < at).nth(on)
    }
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
        let steps =
            self.steps.iter().map(|step| format!("step: {} {} {}", step.kind, spelled(&step.name), place(step)));
        let hop = |hop: &Hop| {
            let step = &self.steps[hop.step];
            let named = step.name.as_ref().map_or_else(|| format!("{}@{}", step.kind, place(step)), Name::to_string);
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
    /// The answer to `write` against `catalog` as it stands just before it, with the paths of
    /// its edges where `paths` says so.
    pub fn of(write: &Write, catalog: &Catalog, dialect: Dialect, paths: bool) -> Answer {
        let answer = Answer { write: write.id.clone(), ..Answer::default() };
        let (found, pieces) = match write.pieces(catalog, dialect) {
            Ok(read) => read,
            Err(refusal) => return answer.refused(refusal),
        };
        tracing::debug!(pieces = pieces.len(), "read");
        let target = &write.target;
        let mut answers = pieces.iter().map(|piece| Answer::of_piece(write, &found, piece, catalog, dialect, paths));
        if write.replaces {
            let answer = answers.next().expect("a replace write is one piece");
            return answer.by_list(write, &found, &pieces[0], catalog, dialect, paths);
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
        answer.merged(answers, &ends, gaps)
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
        paths: bool,
    ) -> Answer {
        let unknown = (&self.columns, &self.refusal, &piece.columns, &write.reads[..]);
        let (None, None, None, [relation]) = unknown else { return self };
        let given = || {
            let (_, listed) = catalog.get(&write.target).filter(|_| catalog.named(relation).is_none())?;
            let columns = write.taken_by_star(&piece.text, relation, listed, dialect)?;
            let given = Answer::of_piece(write, found, piece, &Catalog::alone(relation, columns)?, dialect, paths);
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
    /// edges, with their paths where `paths` says so, and its gaps, or its refusal.
    pub fn of_piece(
        write: &Write,
        found: &RelationName,
        piece: &Piece,
        catalog: &Catalog,
        dialect: Dialect,
        paths: bool,
    ) -> Answer {
        let answer = Answer { write: write.id.clone(), ..Answer::default() };
        let query = match Write::query(&piece.text, dialect) {
            Ok(query) => query,
            Err(refusal) => return answer.refused(refusal),
        };
        let tree = piece.tree.as_ref().map(|tree| (write.sql.as_str(), tree));
        let sql = Sql::of(&piece.text, catalog, dialect, &write.defaults);
        let reach = Reach::of(&sql, &query, tree);
        let answer = Answer { steps: reach.steps.clone(), ..answer };
        let relations = &reach.relations;
        let known: Vec<_> = relations.iter().filter(|relation| catalog.get(relation).is_some()).collect();
        let lacked = workaround::keys_a_side_lacks(&query, &sql);
        let mut gaps: Vec<Gap> = Gap::unknown(relations, catalog).chain(lacked).collect();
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
        let untraced: Vec<Gap> = workaround::ambiguous_relations(&known)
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
        let analysis = match tracing::trace_span!("analyze_query").in_scope(|| analyze_query(&text, options)) {
            Ok(analysis) => analysis,
            Err(error) => {
                gaps.push(Gap::of(GapReason::AnalysisFailed, None, error.to_string()));
                return answer.ended(gaps);
            }
        };
        let order = workaround::unswapped(Answer::order(&outputs, piece, &analysis), piece, &sql, &query, &analysis);
        let order = workaround::unswapped_by_derived_tables(order, &query, dialect);
        let Some(order) = workaround::order_without_cte_lists(order, &query, dialect) else {
            gaps.push(Gap::of(GapReason::AnalysisFailed, None, "the analysis names other output columns"));
            return answer.ended(gaps);
        };
        gaps.extend(workaround::wildcard_arguments(&query, &analysis, &piece.text));
        gaps.extend(workaround::dropped_through_pivots(&checked, &query, &sql, &analysis, &order, &outputs));
        let children = End::of_columns(&write.target, &outputs);
        let reach = reach.with_lineage(&piece.text, paths.then_some(&query), &order, &schema, dialect);
        let own = piece.own.then_some(found);
        let mut uses = Vec::new();
        let (edges, found) = Edge::of_analysis(&analysis, &reach, &children, catalog, own, &folded, &mut uses);
        gaps.extend(found);
        let tree = piece.tree.as_ref().unwrap_or(&query);
        Answer { edges, ..answer }.with_location(write, piece, dialect, &reach, uses, tree).ended(gaps)
    }

    /// This answer, to `piece`, one of `write`'s, with the write's location part under
    /// `dialect`, as [`Write::location`] gives it from `tree`, the piece's in the statement:
    /// where its output columns' expressions start and end, where they are as many as its
    /// columns; and its clauses, each with the edges that `uses` give it, each the path of a
    /// use's scope, as [`scopes`](crate::write::scopes) writes it, its expression path and an
    /// edge that it gives, in the clause that [`Reach::clause`] finds, `reach` being the
    /// piece's.
    pub fn with_location(
        self,
        write: &Write,
        piece: &Piece,
        dialect: Dialect,
        reach: &Reach,
        uses: Vec<((String, &str), Edge)>,
        tree: &Expression,
    ) -> Answer {
        let starts = Place::starts(&write.sql.chars().collect::<Vec<_>>());
        let (mut clauses, expressions) = Write::location(&write.sql, dialect, tree, &|at| Place::at(&starts, at));
        for ((path, head), edge) in uses {
            if let Some(at) = reach.clause(&path, head, &clauses, piece.index) {
                clauses[at].edges.push(edge);
            }
        }
        let count = self.columns.as_ref().map(Vec::len);
        Answer { clauses, expressions: expressions.filter(|expressions| Some(expressions.len()) == count), ..self }
    }

    /// The place of the projection of `analysis` that names each of `outputs`, a piece's
    /// output columns: the one at its place, else as `workaround::reordered` finds it; for a
    /// piece whose outputs map by position, the one at its place. None where the analysis
    /// has more or fewer projections, or one names no projection.
    pub fn order(outputs: &[Name], piece: &Piece, analysis: &QueryAnalysis) -> Option<Vec<usize>> {
        let projections = &analysis.projections;
        let found = (outputs.iter().enumerate()).map(|(place, output)| {
            let named = || projections[place].name.as_deref().is_some_and(|name| output.reported_as(name));
            if piece.columns.is_some() || named() { Some(place) } else { workaround::reordered(projections, output) }
        });
        (projections.len() == outputs.len()).then_some(found).and_then(Iterator::collect)
    }

    /// The answer to the write `id`, which is refused as it is read.
    #[tracing::instrument(level = "debug", name = "answer", skip_all, fields(id = %id))]
    pub fn unread(id: String, refusal: Refusal) -> Answer {
        tracing::debug!(edges = 0, gaps = 0, refused = true, "answered");
        Answer { write: id, ..Answer::default() }.refused(refusal)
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
        self.clauses.sort_by_key(|clause| clause.first);
        let ends: Vec<(&End, &End)> = self.edges.iter().map(|edge| (&edge.parent, &edge.child)).collect();
        let alike = self.clauses.chunk_by(|one, other| one.first == other.first).map(|alike| {
            let edges = alike.iter().flat_map(|clause| clause.edges.clone());
            let edges: Vec<Edge> = edges.filter(|edge| ends.contains(&(&edge.parent, &edge.child))).collect();
            let mut reads: Vec<End> = edges.iter().map(|edge| edge.parent.clone()).collect();
            reads.sort_by_cached_key(End::key);
            reads.dedup();
            Clause { reads, edges, ..alike[0].clone() }
        });
        self.clauses = alike.filter(|clause| !clause.reads.is_empty()).collect();
        self
    }
}

/// The text of `value`, a part of an answer, as protocol 1 spells it; `-` for none.
pub fn spelled(value: &impl Serialize) -> String {
    let value = serde_json::to_value(value).expect("a part of an answer serializes");
    value.as_str().unwrap_or("-").to_string()
}
