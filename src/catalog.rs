// SPDX-License-Identifier: EUPL-1.2
//! What is known of relations' names and columns as each write is read.

use std::collections::{HashMap, HashSet};

use polyglot_sql::validation::ValidationSchema;
use serde::Deserialize;
use serde_json::json;

use crate::answer::Answer;
use crate::dialect::Dialect;
use crate::graph::Graph;
use crate::in_parallel;
use crate::relation::{Name, RelationName, repeated, unrepeated};
use crate::write::{Mode, Write};

/// The request's form of a relation of its catalog: its name and its columns.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declared {
    relation: String,
    columns: Vec<String>,
}

/// What the statements that count for a relation say together of its columns: the columns, as
/// the last of them spells them, or, where two of them differ, all that they name.
#[derive(Clone)]
struct Told {
    columns: Vec<Name>,
    agreed: bool,
}

impl Told {
    /// What `earlier`, if any, and a statement that gives `columns` say together.
    fn with(earlier: Option<Told>, columns: Vec<Name>) -> Told {
        match earlier {
            Some(told) if !told.agreed || told.columns != columns => {
                let all = unrepeated(told.columns.iter().chain(&columns)).cloned().collect();
                Told { columns: all, agreed: false }
            }
            _ => Told { columns, agreed: true },
        }
    }
}

/// What is known of the relations given together, each under the name by which the last
/// statement that counts for it names it: the queries of its replace writes, or, as soon as one
/// of these cannot tell the columns, the lists of them. And the relations of which a replace
/// write that does not parse cannot tell them.
#[derive(Clone, Default)]
pub struct Catalog {
    relations: HashMap<RelationName, Told>,
    untold: HashSet<RelationName>,
}

impl Catalog {
    /// The catalog that the request declares, or why the request is refused.
    pub fn declared(declared: &[Declared], dialect: Dialect, defaults: &[Name]) -> Result<Catalog, String> {
        let mut catalog = Catalog::default();
        for entry in declared {
            let relation = RelationName::read(&entry.relation, dialect, defaults)?;
            let columns =
                (entry.columns.iter()).map(|column| Name::read(column, dialect)).collect::<Result<Vec<_>, _>>()?;
            if catalog.declare(&relation, columns)? {
                return Err(format!("the catalog declares {relation} twice"));
            }
        }
        Ok(catalog)
    }

    /// A catalog that knows `relation` alone, with `columns`; none where it cannot have them.
    pub fn alone(relation: &RelationName, columns: Vec<Name>) -> Option<Catalog> {
        let mut catalog = Catalog::default();
        catalog.declare(relation, columns).ok()?;
        Some(catalog)
    }

    /// Declares `relation` with `columns`, beside its earlier declarations, and says whether
    /// there was one; or why it cannot: no column, or a column twice.
    pub fn declare(&mut self, relation: &RelationName, columns: Vec<Name>) -> Result<bool, String> {
        if columns.is_empty() {
            return Err(format!("the relation {relation} has no column"));
        }
        if let Some(column) = repeated(&columns) {
            return Err(format!("the relation {relation} declares {column} twice"));
        }
        // Removed first, so that its name becomes the later statement's.
        let earlier = self.relations.remove(relation);
        let again = earlier.is_some();
        self.relations.insert(relation.clone(), Told::with(earlier, columns));
        Ok(again)
    }

    /// Defines a relation by `defining`, all its replace writes that parse, in the order in which
    /// they are given, each by its index among `writes` and `answers`: their output columns, in
    /// place of the lists, unless one of these writes, or one that does not parse, cannot tell
    /// them, or is not answered yet.
    pub fn define(&mut self, defining: &[usize], writes: &[&Write], answers: &[Option<Answer>]) {
        let relation = &writes[defining[defining.len() - 1]].target;
        let columns = defining.iter().map(|&at| answers[at].as_ref()?.columns.as_ref()).collect::<Option<Vec<_>>>();
        if let Some(columns) = columns.filter(|_| !self.untold.contains(relation)) {
            // Removed first, so that its name becomes the last write's.
            self.relations.remove(relation);
            let told = columns.into_iter().fold(None, |told, columns| Some(Told::with(told, columns.clone())));
            self.relations.extend(told.map(|told| (relation.clone(), told)));
        }
    }

    /// Records that a replace write of each of `relations` does not parse, so that its columns
    /// are those of its lists alone.
    pub fn untold(&mut self, relations: impl IntoIterator<Item = RelationName>) {
        self.untold.extend(relations);
    }

    /// The relation as the catalog knows it, and its columns, if it knows them.
    pub fn get(&self, relation: &RelationName) -> Option<(&RelationName, &[Name])> {
        let known = self.relations.get_key_value(relation).filter(|(_, told)| told.agreed);
        known.map(|(known, told)| (known, told.columns.as_slice()))
    }

    /// The relation as the last statement that counts for it spells it, and the columns that
    /// these statements name, whether they agree or not.
    pub fn named(&self, relation: &RelationName) -> Option<(&RelationName, &[Name])> {
        self.relations.get_key_value(relation).map(|(known, told)| (known, told.columns.as_slice()))
    }

    /// What the engine is told of the known relations among `relations`: each under its
    /// parts, quoted, and under its full name, which a `*` in a CTE needs, with its
    /// columns, each quoted as its parts are.
    pub fn schema(&self, relations: &[RelationName]) -> ValidationSchema {
        let tables: Vec<_> = (relations.iter().filter_map(|relation| self.get(relation)))
            .map(|(known, columns)| {
                let quoted = known.quoted();
                let mut parts = quoted.iter().rev();
                let columns: Vec<_> = columns.iter().map(|column| json!({"name": column.quoted()})).collect();
                json!({"name": parts.next(), "schema": parts.next(), "aliases": [quoted.join(".")], "columns": columns})
            })
            .collect();
        serde_json::from_value(json!({"tables": tables, "strict": true})).expect("a schema of names and columns")
    }

    /// The answers to `writes`, given together, in their order, each `full` or not, as
    /// [`Answer::of`] says. They are answered in migration order, each against the catalog that
    /// the lists and the writes before it make, a relation being defined once all its replace
    /// writes are answered. Each of [`Graph::waves`] is answered in parallel, then the relations
    /// that it defines are recorded.
    pub fn answers(&mut self, writes: &[&Write], dialect: Dialect, full: bool) -> Vec<Answer> {
        let replacing = Graph::replacing(writes);
        let mut answers: Vec<Option<Answer>> = Vec::new();
        answers.resize_with(writes.len(), Default::default);
        for wave in Graph::waves(&Graph::dependencies(writes)) {
            let answered = in_parallel(&wave, |&at| self.unrecorded_answer(writes[at], dialect, full));
            wave.iter().zip(answered).for_each(|(&at, answer)| answers[at] = Some(answer));
            for &at in wave.iter().filter(|&&at| writes[at].mode == Mode::Replace) {
                self.define(&replacing[&writes[at].target], writes, &answers);
            }
        }
        answers.into_iter().map(|answer| answer.expect("each write is in a wave")).collect()
    }

    /// The answer to `write` against the catalog as it stands just before it, the catalog
    /// unchanged.
    #[tracing::instrument(level = "debug", name = "answer", skip_all, fields(id = %write.id))]
    fn unrecorded_answer(&self, write: &Write, dialect: Dialect, full: bool) -> Answer {
        let answer = Answer::of(write, self, dialect, full);
        let (edges, gaps, refused) = (answer.edges.len(), answer.gaps.len(), answer.refusal.is_some());
        tracing::debug!(replaces = (!refused).then_some(write.mode == Mode::Replace), edges, gaps, refused, "answered");
        answer
    }
}
