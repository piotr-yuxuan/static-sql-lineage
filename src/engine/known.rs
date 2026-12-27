// SPDX-License-Identifier: EUPL-1.2
//! What is known of the relations that a text of SQL reads.

use crate::shared::name::{Name, RelationName};

/// What is known of relations' names and columns, which the concept Catalog alone gives.
pub trait Known: Sync {
    /// The relation as it is known, and its columns, if they are known.
    fn get(&self, relation: &RelationName) -> Option<(&RelationName, &[Name])>;

    /// The relation as the last statement that counts for it spells it, and the columns that
    /// these statements name, whether they agree or not.
    fn named_by_any(&self, relation: &RelationName) -> Option<(&RelationName, &[Name])>;
}
