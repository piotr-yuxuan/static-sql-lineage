// SPDX-License-Identifier: EUPL-1.2
//! What is known of relations' names and columns.

use std::collections::{HashMap, HashSet};

use crate::engine::known::Known;
use crate::shared::name::{Name, RelationName};
use crate::shared::text::{repeated, unrepeated};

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

    /// Defines `relation`, as the last of its replace writes names it, by `columns`, the output
    /// columns of each of these writes that parses, in the order in which they are given, in place
    /// of the lists; unless one of these writes, whose columns are none, or one that does not
    /// parse, cannot tell them.
    pub fn define<'a>(&mut self, relation: &RelationName, columns: impl IntoIterator<Item = Option<&'a Vec<Name>>>) {
        let columns = columns.into_iter().collect::<Option<Vec<_>>>();
        if let Some(columns) = columns.filter(|_| !self.untold.contains(relation)) {
            // Removed first, so that its name becomes the last write's.
            self.relations.remove(relation);
            let told = columns.into_iter().fold(None, |told, columns| Some(Told::with(told, columns.clone())));
            self.relations.extend(told.map(|told| (relation.clone(), told)));
        }
    }

    /// The relations of which it knows the columns.
    pub fn relations(&self) -> impl Iterator<Item = &RelationName> {
        self.relations.keys()
    }

    /// Records that a replace write of each of `relations` is refused before its query is read, so that its columns
    /// are those of its lists alone.
    pub fn record_refused(&mut self, relations: impl IntoIterator<Item = RelationName>) {
        self.untold.extend(relations);
    }
}

impl Known for Catalog {
    /// The relation as the catalog knows it, and its columns, if it knows them.
    fn get(&self, relation: &RelationName) -> Option<(&RelationName, &[Name])> {
        let known = self.relations.get_key_value(relation).filter(|(_, told)| told.agreed);
        known.map(|(known, told)| (known, told.columns.as_slice()))
    }

    /// The relation as the last statement that counts for it spells it, and the columns that
    /// these statements name, whether they agree or not.
    fn named_by_any(&self, relation: &RelationName) -> Option<(&RelationName, &[Name])> {
        self.relations.get_key_value(relation).map(|(known, told)| (known, told.columns.as_slice()))
    }
}
