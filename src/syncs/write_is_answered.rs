// SPDX-License-Identifier: EUPL-1.2
//! A write is answered: what is read of it, its queries, its steps and its places, is given to
//! Answer, with what the catalog knows; and the answer comes back with the places of what it names.

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

use crate::answer::{Answer, ClauseAt, Query, Question, Refusal, Uses};
use crate::catalog::Catalog;
use crate::engine::grammar::{Grammar, WALK};
use crate::engine::known::Known;
use crate::engine::scoped::Scoped;
use crate::engine::sql::Sql;
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};
use crate::shared::parallel::in_parallel;
use crate::shared::text::spelled;
use crate::write::{Graph, Location, Mode, Nesting, Piece, Place, Position, Step, Unread, Write};

/// A write of a request, read before it is answered: its id and its target; the write, or why it is
/// not read; and whether it hides the columns of its target, so that nobody can tell them by the
/// writes that fill it.
pub struct Given {
    pub id: String,
    pub target: RelationName,
    pub read: Result<Write, Unread>,
    pub hides: bool,
}

/// A write with its answer, as protocol 1 tells them: its id; the steps of its query, in the order
/// of their places; where each output column's expression starts and ends, in the order of the
/// columns, where the location part places each; its answer; and the clauses that this lists, each by its
/// words, with the places of its first and its last character, where the location part gives them.
pub struct Answered {
    pub write: String,
    pub steps: Vec<Step>,
    pub expressions: Option<Vec<(Place, Place)>>,
    pub answer: Answer,
    pub clauses: Vec<(String, Option<[Place; 2]>)>,
}

/// A clause of a write, with the columns that its answer says that it reads.
#[derive(Serialize)]
pub struct Listed<'a> {
    pub keyword: &'a str,
    pub place: Option<Place>,
    pub end: Option<Place>,
    pub reads: &'a [End],
}

impl From<Unread> for Refusal {
    /// The refusal of a write whose statement is not read, for the same reason.
    fn from(unread: Unread) -> Refusal {
        Refusal { reason: spelled(&unread.reason), detail: unread.detail }
    }
}

impl Answered {
    /// The answers to `given`, the writes of a request, together, in their order, against
    /// `catalog`, the request's: those that are read, as [`Answered::all`] gives them, and the
    /// refusal of each other. The catalog cannot tell by its writes the columns of a target that
    /// one hides.
    pub fn given(mut given: Vec<Given>, mut catalog: Catalog, dialect: &dyn Grammar) -> Vec<Answered> {
        given
            .iter_mut()
            .enumerate()
            .for_each(|(rank, given)| given.read.iter_mut().for_each(|write| write.rank = rank));
        catalog.untold(given.iter().filter(|given| given.hides).map(|given| given.target.clone()));
        let writes: Vec<&Write> = given.iter().flat_map(|given| &given.read).collect();
        let mut answered = Answered::all(&writes, &mut catalog, dialect, true).into_iter();
        let answers = given.into_iter().map(|given| match given.read {
            Ok(_) => answered.next().expect("an answer to each write that is read"),
            Err(unread) => Answered::unread(given.id, unread),
        });
        answers.collect()
    }

    /// The answers to `writes`, given together, in their order, each `full` or not, as
    /// [`Answered::of`] says. They are answered in migration order, each against `catalog` as the
    /// lists and the writes before it make it, a relation being defined once all its replace
    /// writes are answered. Each of [`Graph::waves`] is answered in parallel, then the relations
    /// that it defines are recorded.
    pub fn all(writes: &[&Write], catalog: &mut Catalog, dialect: &dyn Grammar, full: bool) -> Vec<Answered> {
        let replacing = Graph::replacing(writes);
        let mut answers: Vec<Option<Answered>> = Vec::new();
        answers.resize_with(writes.len(), Default::default);
        for wave in Graph::waves(&Graph::dependencies(writes)) {
            let answered = in_parallel(&wave, |&at| {
                let write = writes[at];
                Answered::logged(&write.id, Some(write.mode), || Answered::of(write, catalog, dialect, full))
            });
            wave.iter().zip(answered).for_each(|(&at, answer)| answers[at] = Some(answer));
            for &at in wave.iter().filter(|&&at| writes[at].mode == Mode::Replace) {
                let defining = &replacing[&writes[at].target];
                let columns = defining.iter().map(|&at| answers[at].as_ref()?.answer.columns.as_ref());
                catalog.define(&writes[defining[defining.len() - 1]].target, columns);
            }
        }
        answers.into_iter().map(|answer| answer.expect("each write is in a wave")).collect()
    }

    /// The answer to `write` against `catalog` as it stands just before it, `full` or not: only
    /// then with its steps, the paths of its edges, its clauses and its expressions.
    pub fn of(write: &Write, catalog: &Catalog, dialect: &dyn Grammar, full: bool) -> Answered {
        let location = full.then(|| Location::of(&write.sql, dialect));
        let answered = Answered::whole(write, catalog, dialect, location.as_ref());
        let answered = answered.unwrap_or_else(|refusal| Answered::refused(write.id.clone(), refusal));
        let clauses = answered.answer.clauses.iter().filter_map(|listed| match &listed.clause {
            ClauseAt::Placed(at) => {
                let clause = &location.as_ref()?.clauses[*at];
                Some((clause.keyword.clone(), Some([clause.place, clause.end])))
            }
            ClauseAt::Unplaced(_, keyword) => Some((keyword.clone(), None)),
        });
        Answered { clauses: clauses.collect(), ..answered }
    }

    /// The answer to `write` against `catalog`, from those to the pieces that its statement is read
    /// into, its clauses not yet placed; or why it is refused.
    pub fn whole(
        write: &Write,
        catalog: &Catalog,
        dialect: &dyn Grammar,
        location: Option<&Location>,
    ) -> Result<Answered, Refusal> {
        let (found, pieces) = write.pieces(catalog, dialect)?;
        let mut answers =
            pieces.iter().map(|piece| Answered::of_piece(write, &found, piece, catalog, dialect, location));
        if write.mode == Mode::Replace {
            let answered = answers.next().expect("a replace write is one piece")?;
            return Ok(answered.by_list(write, &found, &pieces[0], catalog, dialect, location));
        }
        let answers = answers.collect::<Result<_, _>>()?;
        Ok(Answered::merged(write, &found, &pieces, answers, catalog))
    }

    /// The answer to the contribute write `write`, whose target its statement names `found`, from
    /// `answers`, those to its `pieces`, against `catalog`: each piece's steps among the write's,
    /// and the columns of the target that the pieces write, as [`Answer::merged`] takes them.
    pub fn merged(
        write: &Write,
        found: &RelationName,
        pieces: &[Piece],
        answers: Vec<Answered>,
        catalog: &dyn Known,
    ) -> Answered {
        let steps = Step::merged(answers.iter().flat_map(|piece| piece.steps.clone()).collect());
        let at = |step: &Step| steps.iter().position(|known| known == step).expect("a step of a piece is merged");
        let answers = answers.into_iter().map(|piece| (piece.answer, piece.steps.iter().map(at).collect())).collect();
        let known = catalog.get(&write.target).map(|(_, columns)| columns);
        let (columns, named) = (Piece::target_columns(pieces, known), Piece::target_columns(pieces, None));
        let answer = Answer::merged(answers, (&write.target, found), columns, &named, catalog).told();
        Answered { write: write.id.clone(), steps, expressions: None, answer, clauses: Vec::new() }
    }

    /// The answer to `piece`, one of `write`'s, whose target the statement names `found`, against
    /// `catalog`; with its steps, its edges' paths, its clauses and its expressions where
    /// `location` gives the write's location part; or why the write is refused.
    pub fn of_piece(
        write: &Write,
        found: &RelationName,
        piece: &Piece,
        catalog: &dyn Known,
        dialect: &dyn Grammar,
        location: Option<&Location>,
    ) -> Result<Answered, Refusal> {
        if *WALK {
            return Answered::walked(write, found, piece, catalog, dialect, location);
        }
        let tree = piece.query(dialect)?;
        let sql = Sql::of(&piece.text, dialect, &write.defaults, Some(catalog));
        let root = dialect.scope(&tree);
        let scopes = Scoped::all(&root, Some(&sql));
        let steps = location.map_or_else(Vec::new, |_| piece.steps(&scopes, &sql, &write.sql));
        let written = piece.written(&write.sql);
        let query = Query {
            sql: &sql,
            tree: &tree,
            written,
            scopes: &scopes,
            relations: Write::relations(&scopes, &sql, &tree),
            steps: location.map(|_| steps.iter().map(|step| (&step.scope, &step.columns[..])).collect()),
            outputs: Write::outputs(&sql, &tree, piece.columns.as_deref()).map_err(Refusal::from),
            mapped: piece.columns.is_some(),
            target: &write.target,
            own: piece.own.then_some(found),
            clause: &|used| location?.clause(used, &steps, piece.index),
        };
        let answer = Answer::of(&query, catalog)?;
        let count = answer.columns.as_deref().map_or(0, <[Name]>::len);
        let expressions = location.filter(|_| answer.traced);
        let expressions = expressions.and_then(|location| location.expressions(written.1, count));
        Ok(Answered { write: write.id.clone(), steps, expressions, answer, clauses: Vec::new() })
    }

    /// The answer that [`Answered::of_piece`] gives, by the walk.
    pub fn walked(
        write: &Write,
        found: &RelationName,
        piece: &Piece,
        catalog: &dyn Known,
        dialect: &dyn Grammar,
        location: Option<&Location>,
    ) -> Result<Answered, Refusal> {
        let (text, tree) = piece.written(&write.sql);
        let sql = Sql::of(text, dialect, &write.defaults, Some(catalog));
        let queries = Nesting::queries(tree, &sql);
        let uses = Uses::of(&queries, &sql);
        let (steps, indices) = location.map(|_| Step::of_queries(&queries, &sql)).unzip();
        let steps = steps.unwrap_or_default();
        let known = (write.mode == Mode::Contribute).then(|| catalog.get(&write.target)).flatten();
        let asked = Question {
            queries: &queries,
            uses: &uses,
            steps: indices.as_deref(),
            outputs: Write::mapped(queries.all[0].names().told(), piece.columns.as_deref()).map_err(Refusal::from),
            target: &write.target,
            known: known.map(|(_, columns)| columns),
            own: piece.own.then_some(found),
            clause: &|used| location?.clause(used, &steps, piece.index),
        };
        let answer = Answer::walked(&asked, catalog)?;
        let count = answer.columns.as_deref().map_or(0, <[Name]>::len);
        let expressions = location.filter(|_| answer.traced);
        let expressions = expressions.and_then(|location| location.expressions(tree, count));
        Ok(Answered { write: write.id.clone(), steps, expressions, answer, clauses: Vec::new() })
    }

    /// This answer, to `piece`, the query of the replace write `write`, whose statement names its
    /// target `found`; or, where a `*` leaves its output columns unknown, that with the edges that
    /// the list of its target's columns in `catalog` tells, as [`Answer::by_list`] gives them.
    pub fn by_list(
        self,
        write: &Write,
        found: &RelationName,
        piece: &Piece,
        catalog: &Catalog,
        dialect: &dyn Grammar,
        location: Option<&Location>,
    ) -> Answered {
        let given = || {
            let relation = self.answer.starred(piece.columns.is_some(), &write.reads, catalog)?;
            let (_, listed) = catalog.get(&write.target)?;
            let all = Catalog::alone(relation, listed.to_vec())?;
            let columns = write.taken_by_star(&piece.text, &all, listed, dialect)?;
            let taken = Catalog::alone(relation, columns)?;
            Some((listed, Answered::of_piece(write, found, piece, &taken, dialect, location).ok()?))
        };
        let answer = match given() {
            Some((listed, given)) => self.answer.by_list(listed, given.answer),
            None => self.answer,
        };
        Answered { answer: answer.told(), ..self }
    }

    /// The answer that `answered` makes to the write `id`, logged: its mode, `mode`, unless it is
    /// refused, its numbers of edges and of gaps, and whether it is refused.
    #[tracing::instrument(target = "static_sql_lineage::answer", level = "info", name = "answer", skip_all, fields(id = %id))]
    pub fn logged(id: &str, mode: Option<Mode>, answered: impl FnOnce() -> Answered) -> Answered {
        let answered = answered();
        let answer = &answered.answer;
        let (edges, gaps, refused) = (answer.edges.len(), answer.gaps.len(), answer.refusal.is_some());
        let replaces = mode.filter(|_| !refused).map(|mode| mode == Mode::Replace);
        tracing::info!(target: "static_sql_lineage::answer", replaces, edges, gaps, refused, "answered");
        answered
    }

    /// The answer to the write `id`, which is refused as it is read.
    pub fn unread(id: String, unread: Unread) -> Answered {
        Answered::logged(&id.clone(), None, || Answered::refused(id, unread.into()))
    }

    /// The answer to the write `id`, refused, with nothing traced.
    fn refused(id: String, refusal: Refusal) -> Answered {
        let answer = Answer::refused(refusal);
        Answered { write: id, steps: Vec::new(), expressions: None, answer, clauses: Vec::new() }
    }

    /// Moves the places of the steps, the clauses and the expressions of the answer, to a write that
    /// stands at `position` in its file, to where they are in that file.
    pub fn place_in(&mut self, position: &Position) {
        let steps = self.steps.iter_mut().filter_map(|step| step.place.as_mut());
        let clauses = self.clauses.iter_mut().flat_map(|(_, places)| places.iter_mut().flatten());
        let expressions = self.expressions.iter_mut().flatten().flat_map(|(place, end)| [place, end]);
        steps.chain(clauses).chain(expressions).for_each(|place| *place = position.at(place.offset));
    }

    /// The clauses that the answer lists, each with what it reads.
    pub fn listed(&self) -> impl Iterator<Item = Listed<'_>> {
        self.clauses.iter().zip(&self.answer.clauses).map(|((keyword, places), listed)| {
            let [place, end] = places.map_or([None; 2], |places| places.map(Some));
            Listed { keyword, place, end, reads: &listed.reads }
        })
    }
}

impl Serialize for Answered {
    /// The answer in the order in which protocol 1 lists its fields.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut told = serializer.serialize_struct("Answered", 8)?;
        told.serialize_field("write", &self.write)?;
        told.serialize_field("columns", &self.answer.columns)?;
        told.serialize_field("expressions", &self.expressions)?;
        told.serialize_field("steps", &self.steps)?;
        told.serialize_field("edges", &self.answer.edges)?;
        told.serialize_field("clauses", &self.listed().collect::<Vec<_>>())?;
        told.serialize_field("gaps", &self.answer.gaps)?;
        told.serialize_field("refusal", &self.answer.refusal)?;
        told.end()
    }
}
