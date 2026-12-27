// SPDX-License-Identifier: EUPL-1.2
//! What is said of one write: its output columns, its edges, its gaps and its refusal.

use std::collections::{HashMap, HashSet};

use polyglot_sql::expressions::Expression;
use polyglot_sql::validation::ValidationSchema;
use polyglot_sql::{QueryAnalysis, ValidationError, ValidationSeverity};
use serde::Serialize;

use crate::engine::known::Known;
use crate::engine::naming::projected_as;
use crate::engine::query::Queries;
use crate::engine::scoped::{ClauseUse, ScopePath, Scoped};
use crate::engine::sql::Sql;
use crate::engine::workaround;
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};

mod deciding;
mod edge;
mod reach;
mod routes;
mod uses;
mod ways;

pub use deciding::Deciding;
pub use edge::{Edge, Hop, Kind, Paths};
pub use reach::{Holder, Key, Reach, Reaching, filters};
pub use routes::Routes;
pub use uses::{Missed, Use, Used, Uses};
pub use ways::{Reached, Ways};

/// The answer to one query that a write is read into, then to the whole write.
#[derive(Default)]
pub struct Answer {
    /// The output columns, when they are all known and the write is not refused.
    pub columns: Option<Vec<Name>>,
    /// Whether the engine traced the query: where it did not, a gap or the refusal says why.
    pub traced: bool,
    pub edges: Vec<Edge>,
    /// The clauses that hold a use from which an edge comes, in their order in the write.
    pub clauses: Vec<ClauseReads>,
    pub gaps: Vec<Gap>,
    pub refusal: Option<Refusal>,
}

/// A clause that an answer lists: by its index among those of its write, or, where these lack it, by its
/// index among those of the walk, with its words.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClauseAt {
    Placed(usize),
    Unplaced([usize; 2], String),
}

/// A clause that an answer lists; and the columns of relations that it reads, each the parent of an edge that
/// one of its uses gives, with those edges.
pub struct ClauseReads {
    pub clause: ClauseAt,
    pub reads: Vec<End>,
    edges: Vec<Edge>,
}

/// What paths need of the steps of a query, in their order in the write: the path of each one's
/// scope and the names of its columns; none where nobody asks for paths.
pub type Steps<'q> = Option<Vec<(&'q ScopePath, &'q [Option<Name>])>>;

/// A query whose columns are followed, with what is read of it in its write: its text, `sql`, and
/// its tree there; the text and the tree that its statement gives it, its own where the statement
/// is that query; its scopes; the relations that it reads; its steps; the
/// names of its output columns, or the relation whose `*` leaves them unknown, if any, or why they
/// make the write refused; whether they map by position onto those of the write's target,
/// `target`; `own`, that target as the statement names it, where the query reads the target's own
/// row, whose conditions give no edge; and the index of the clause of the write that holds a use,
/// none where nobody asks for clauses.
pub struct Query<'q> {
    pub sql: &'q Sql<'q>,
    pub tree: &'q Expression,
    pub written: (&'q str, &'q Expression),
    pub scopes: &'q [Scoped<'q>],
    pub relations: Vec<RelationName>,
    pub steps: Steps<'q>,
    pub outputs: Result<Result<Vec<Name>, Option<String>>, Refusal>,
    pub mapped: bool,
    pub target: &'q RelationName,
    pub own: Option<&'q RelationName>,
    pub clause: &'q dyn Fn(&ClauseUse) -> Option<usize>,
}

/// A query whose columns are followed by the walk, with what is read of it in its write: the queries
/// that it holds, itself the first, and what these read; the step that each is, by its index among the
/// write's, none where nobody asks for paths; the names of its output columns, or the relation whose
/// `*` leaves them unknown, if any, or why they make the write refused; the write's target, with its
/// columns, where the write does not define them and they are known, and as the statement names it, where
/// the query reads the target's own row, none elsewhere; and the index of the clause of the write that
/// holds a use, none where nobody asks for clauses.
pub struct Question<'q, 't> {
    pub queries: &'q Queries<'t>,
    pub uses: &'q Uses<'q, 't>,
    pub steps: Option<&'q [Option<usize>]>,
    pub outputs: Result<Result<Vec<Name>, Option<String>>, Refusal>,
    pub target: &'q RelationName,
    pub known: Option<&'q [Name]>,
    pub own: Option<&'q RelationName>,
    pub clause: &'q dyn Fn(&ClauseUse) -> Option<usize>,
}

/// A place where an edge may be missing, and why.
#[derive(Debug, Serialize)]
pub struct Gap {
    pub reason: GapReason,
    /// The relation it concerns, or the table function that an `unattributed_use` gap names, as
    /// the write's SQL spells it.
    pub relation: Option<String>,
    /// The output column it concerns.
    pub column: Option<Name>,
    detail: Box<str>,
}

impl Gap {
    /// A gap of `reason` that concerns no relation, and the output column `column`, if any.
    pub fn of(reason: GapReason, column: Option<Name>, detail: impl Into<Box<str>>) -> Gap {
        Gap { reason, relation: None, column, detail: detail.into() }
    }

    /// Its reason, its relation, its column as it is spelled, and its detail, by which gaps are
    /// ordered and one is told once.
    fn key(&self) -> (GapReason, Option<String>, Option<String>, Box<str>) {
        (self.reason, self.relation.clone(), self.column.as_ref().map(Name::to_string), self.detail.clone())
    }

    /// The gap of each of `relations` whose columns `catalog` does not know, as nothing gives
    /// them, or as the statements that do differ.
    fn unknown<'a>(
        relations: impl IntoIterator<Item = &'a RelationName>,
        catalog: &dyn Known,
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

/// Why an edge may be missing; in the order of their names, by which gaps are ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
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
#[derive(Clone, Debug, Serialize)]
pub struct Refusal {
    /// The reason, one word, as protocol 1 spells it.
    pub reason: String,
    pub detail: String,
}

impl Refusal {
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
        (!errors.is_empty()).then(|| Refusal { reason: "invalid".to_string(), detail: errors.join("; ") })
    }
}

impl Question<'_, '_> {
    /// The gaps of the relations that `catalog` does not know, and of the forms that nothing here reads.
    pub fn unread(&self, catalog: &dyn Known) -> Vec<Gap> {
        let forms = self.queries.unknown.iter().chain(&self.uses.unknown);
        let forms =
            forms.map(|form| Gap::of(GapReason::AnalysisFailed, None, format!("the tool does not read {form}")));
        Gap::unknown(self.queries.relations(), catalog).chain(forms).collect()
    }

    /// The gap of a `*` whose columns are unknown, by `relation` if it is one, with those of the functions
    /// that decide the rows, which `rows` reach.
    pub fn starred(&self, relation: Option<String>, rows: &Reached) -> Vec<Gap> {
        let star = Gap { relation, ..Gap::of(GapReason::Wildcard, None, "the columns of a * are unknown") };
        let unread = self.uses.met(&Reached::new(), rows).1.into_iter().filter(|missed| missed.relation.is_some());
        unread.map(|missed| missed.gap(None)).chain([star]).collect()
    }

    /// The edges to `child`, an output column, from `ends`, those that it reaches, each with its kind, by
    /// `paths`; but for the conditions on the target's own row.
    pub fn edges(&self, ends: Vec<(usize, Kind)>, child: &End, paths: &HashMap<usize, Paths>) -> Vec<Edge> {
        let own = |end: usize| self.own.is_some_and(|own| *own == self.uses.ends[end].relation);
        let ends = ends.into_iter().filter(|(end, kind)| *kind != Kind::Rows || !own(*end));
        let edge = |(end, kind): (usize, Kind)| Edge {
            parent: self.uses.ends[end].clone(),
            child: child.clone(),
            kind,
            paths: paths.get(&end).cloned().flatten(),
        };
        ends.map(edge).collect()
    }
}

impl Answer {
    /// The answer to `query` against `catalog`: its output columns, its edges and its gaps, with
    /// their paths and its clauses where it gives what they need; or why its write is refused.
    pub fn of(query: &Query, catalog: &dyn Known) -> Result<Answer, Refusal> {
        let (sql, tree, dialect) = (query.sql, query.tree, query.sql.dialect);
        let lacked = workaround::keys_a_side_lacks(query.scopes, sql);
        let mut gaps: Vec<Gap> = Gap::unknown(&query.relations, catalog).chain(lacked).collect();
        let schema = catalog.schema(&query.relations);
        // But for the columns of a table function, which the engine does not know.
        let checked = workaround::without_function_columns(dialect.checked(sql.text, &schema), tree, sql);
        gaps.extend(workaround::unread_functions(query.written, dialect));
        let (keys, natural) =
            (workaround::folded_keys(query.scopes, sql), workaround::folded_natural(query.scopes, sql));
        let through = workaround::folded_through_pivots(query.scopes, sql);
        let folded = [workaround::folded(&checked, query.scopes, sql), keys, natural, through].concat();
        if let Some(refusal) = Refusal::invalid(&checked, tree) {
            return Err(refusal);
        }
        let outputs = match query.outputs.clone()? {
            Ok(outputs) => outputs,
            Err(relation) => {
                gaps.push(Gap { relation, ..Gap::of(GapReason::Wildcard, None, "the columns of a * are unknown") });
                return Ok(Answer::default().ended(gaps));
            }
        };
        let (analysis, order) = match Answer::analyzed(query, &schema, &outputs) {
            Ok(analyzed) => analyzed,
            Err(untraced) => {
                gaps.extend(untraced);
                return Ok(Answer { columns: Some(outputs), ..Answer::default() }.ended(gaps));
            }
        };
        gaps.extend(workaround::wildcard_arguments(tree, &analysis, sql.text));
        gaps.extend(workaround::dropped_through_pivots(&checked, tree, sql, &analysis, &order, &outputs));
        let children = End::of_columns(query.target, &outputs);
        let reach = Reach::of(query).with_outputs(&order, &schema);
        let (edges, found, uses) = Edge::of_analysis(&analysis, &reach, &children, catalog, &folded);
        gaps.extend(found);
        let read = |(used, edge)| {
            Some(ClauseReads { clause: ClauseAt::Placed((query.clause)(&used)?), reads: Vec::new(), edges: vec![edge] })
        };
        let clauses = uses.into_iter().filter_map(read).collect();
        Ok(Answer { columns: Some(outputs), traced: true, edges, clauses, ..Answer::default() }.ended(gaps))
    }

    /// The answer to `asked` against `catalog`, by the walk: its output columns, its edges and its gaps,
    /// with their paths and its clauses where it gives what they need; or why its write is refused.
    pub fn walked(asked: &Question, catalog: &dyn Known) -> Result<Answer, Refusal> {
        if let Some(detail) = &asked.uses.refused {
            return Err(Refusal { reason: "invalid".to_string(), detail: detail.clone() });
        }
        let ways = Ways { uses: asked.uses, steps: asked.steps };
        let rows = ways.reached(&[Use::rows(0)], false);
        let mut gaps = asked.unread(catalog);
        let outputs = match asked.outputs.clone()? {
            Ok(outputs) => outputs,
            Err(relation) => {
                gaps.extend(asked.starred(relation, &rows));
                return Ok(Answer::default().ended(gaps));
            }
        };
        let (mut edges, mut read) = (Vec::new(), HashSet::new());
        for (index, child) in End::of_columns(asked.target, &outputs).iter().enumerate() {
            let values = ways.reached(&asked.uses.columns[0][index], false);
            let (ends, unknown) = asked.uses.met(&values, &rows);
            edges.extend(asked.edges(ends, child, &ways.paths(index)).into_iter().map(|edge| (Some(index), edge)));
            gaps.extend(unknown.into_iter().map(|missed| missed.gap(Some(&child.column))));
            // A column that the target lacks has a gap, and no edge for a clause to give.
            if asked.known.is_none_or(|known| known.contains(&child.column)) {
                read.extend(values.into_keys().chain(rows.keys().copied()));
            }
        }
        let clauses = ways.clauses(&read, asked.clause);
        Ok(Answer { columns: Some(outputs), traced: true, edges: Edge::ordered(edges), clauses, ..Answer::default() }
            .ended(gaps))
    }

    /// The answer to a write that is refused: nothing of it is traced.
    pub fn refused(refusal: Refusal) -> Answer {
        Answer { refusal: Some(refusal), ..Answer::default() }
    }

    /// This answer to a whole write, its clauses without the edges that their uses give, many times
    /// what they read: no other query's answer is to be merged with it.
    pub fn told(mut self) -> Answer {
        self.clauses.iter_mut().for_each(|listed| listed.edges = Vec::new());
        self
    }

    /// The relation from which a `*` takes the output columns that this answer, to a query that
    /// reads `reads`, leaves unknown, where the list of the target's columns may tell them: the one
    /// that the query reads alone, which `catalog` says that nobody describes; none for a query
    /// whose columns are `mapped` by position.
    pub fn starred<'a>(
        &self,
        mapped: bool,
        reads: &'a [RelationName],
        catalog: &dyn Known,
    ) -> Option<&'a RelationName> {
        match (&self.columns, &self.refusal, mapped, reads) {
            (None, None, false, [relation]) => Some(relation).filter(|relation| catalog.named(relation).is_none()),
            _ => None,
        }
    }

    /// This answer, whose output columns a `*` leaves unknown, with the edges that `listed`, the
    /// list of its target's columns, tells: those of `given`, the answer to the same query where
    /// the relation that [`Answer::starred`] finds has the columns that the `*` takes, if it gives
    /// the list, neither more nor less. The gaps stay, and the output columns are still unknown.
    pub fn by_list(self, listed: &[Name], given: Answer) -> Answer {
        if given.columns.as_deref() != Some(listed) {
            return self;
        }
        Answer { columns: None, gaps: self.gaps, ..given }
    }

    /// The answer to a contribute write, whose target, `target`, its statement names `found`, from
    /// the answers to its queries, each with the index among the write's steps of each of its own:
    /// their edges to `columns`, those of the target that they write, one per pair of columns, of
    /// the first kind, their clauses and their gaps, with one for the target that `catalog` does
    /// not know, and for each column of `named`, those that the statement names, that it lacks. Its
    /// output columns are unknown where the target is.
    pub fn merged(
        answers: Vec<(Answer, Vec<usize>)>,
        (target, found): (&RelationName, &RelationName),
        columns: Vec<Name>,
        named: &[Name],
        catalog: &dyn Known,
    ) -> Answer {
        let lacked = named.iter().filter(|column| !columns.contains(column)).map(|column| {
            Gap::of(GapReason::UnresolvedReference, Some(column.clone()), format!("{found} has no column {column}"))
        });
        let mut gaps: Vec<Gap> = Gap::unknown([found], catalog).chain(lacked).collect();
        let traced = answers.iter().all(|(answer, _)| answer.traced);
        let (ends, mut edges, mut clauses) = (End::of_columns(target, &columns), Vec::new(), Vec::new());
        for (mut answer, steps) in answers {
            for hop in answer.edges.iter_mut().flat_map(|edge| edge.paths.iter_mut().flatten().flatten()) {
                hop.step = steps[hop.step];
            }
            edges.extend(answer.edges.into_iter().map(|edge| (ends.iter().position(|end| *end == edge.child), edge)));
            gaps.extend(answer.gaps);
            clauses.extend(answer.clauses);
        }
        let columns = catalog.get(target).map(|_| columns);
        Answer { columns, traced, edges: Edge::ordered(edges), clauses, ..Answer::default() }.ended(gaps)
    }

    /// The engine's analysis of `query` against `schema`, that of the known relations, with the
    /// place of the projection that gives each of `outputs`, its output columns; or the gaps that
    /// say why there is none: those of a query that the engine misreads, which is not analyzed, its
    /// columns kept, or that of an analysis that fails.
    pub fn analyzed(
        query: &Query,
        schema: &ValidationSchema,
        outputs: &[Name],
    ) -> Result<(QueryAnalysis, Vec<usize>), Vec<Gap>> {
        let (sql, tree, dialect) = (query.sql, query.tree, query.sql.dialect);
        let known: Vec<_> = query.relations.iter().filter(|relation| sql.columns(relation).is_some()).collect();
        let misread: Vec<Gap> = workaround::ambiguous_relations(&known)
            .chain(workaround::taken_for_ctes(tree, query.scopes, sql))
            .chain(workaround::unread_pivots(tree))
            .chain(workaround::misnamed_pivots(tree))
            .chain(workaround::listed_tables(tree))
            .chain(workaround::folded_pivot_columns(tree, sql))
            .collect();
        if !misread.is_empty() {
            return Err(misread);
        }
        let failed = |detail: String| vec![Gap::of(GapReason::AnalysisFailed, None, detail)];
        let analysis = dialect.analyzed(sql.text, schema).map_err(|error| failed(error.to_string()))?;
        let order = Answer::order(outputs, query.mapped, &analysis);
        let order = workaround::unswapped(order, query.mapped, sql, tree, &analysis);
        let order = workaround::unswapped_by_derived_tables(order, tree, dialect);
        let order = workaround::order_without_cte_lists(order, tree, query.scopes, dialect);
        Ok((analysis, order.ok_or_else(|| failed("the analysis names other output columns".to_string()))?))
    }

    /// The edges whose paths have a hop at `column` of one of `steps`, by their indices.
    pub fn through(&self, steps: &[usize], column: &Name) -> impl Iterator<Item = &Edge> {
        let hopped = move |hop: &Hop| steps.contains(&hop.step) && hop.column.as_ref() == Some(column);
        self.edges.iter().filter(move |edge| edge.paths.iter().flatten().flatten().any(hopped))
    }

    /// The number of its edges whose paths are not known.
    pub fn unrouted(&self) -> usize {
        self.edges.iter().filter(|edge| edge.paths.is_none()).count()
    }

    /// The index of the projection of `analysis` that names each of `outputs`, a query's
    /// output columns: the one at its index, else as `workaround::reordered` finds it; for
    /// outputs that are `mapped` by position, the one at its index. None where the analysis
    /// has more or fewer projections, or one names no projection.
    pub fn order(outputs: &[Name], mapped: bool, analysis: &QueryAnalysis) -> Option<Vec<usize>> {
        let projections = &analysis.projections;
        let found = (outputs.iter().enumerate()).map(|(index, output)| {
            if mapped || projected_as(&projections[index], output) {
                Some(index)
            } else {
                workaround::reordered(projections, output)
            }
        });
        (projections.len() == outputs.len()).then_some(found).and_then(Iterator::collect)
    }

    /// This answer with `gaps`, in their order, each once; and its clauses in their order,
    /// each once with the edges of all its uses whose ends are those of one of its
    /// edges, and their parents as what it reads, or those of the columns that the walk says that it
    /// reads, ordered as edges' parents are, each once, a clause that reads none left out.
    fn ended(mut self, mut gaps: Vec<Gap>) -> Answer {
        gaps.sort_by_cached_key(Gap::key);
        gaps.dedup_by_key(|gap| gap.key());
        self.gaps = gaps;
        self.clauses.sort_by(|one, other| one.clause.cmp(&other.clause));
        let ends: HashSet<(&End, &End)> = self.edges.iter().map(|edge| (&edge.parent, &edge.child)).collect();
        let alike = self.clauses.chunk_by(|one, other| one.clause == other.clause).map(|alike| {
            let edges = alike.iter().flat_map(|listed| listed.edges.clone());
            let edges: Vec<Edge> = edges.filter(|edge| ends.contains(&(&edge.parent, &edge.child))).collect();
            let walked = alike.iter().filter(|listed| listed.edges.is_empty()).flat_map(|listed| &listed.reads);
            let walked = walked.filter(|end| self.edges.iter().any(|edge| edge.parent == **end));
            let mut reads: Vec<End> = edges.iter().map(|edge| &edge.parent).chain(walked).cloned().collect();
            reads.sort_by_cached_key(End::key);
            reads.dedup();
            ClauseReads { clause: alike[0].clause.clone(), reads, edges }
        });
        self.clauses = alike.filter(|listed| !listed.reads.is_empty()).collect();
        self
    }
}
