// SPDX-License-Identifier: EUPL-1.2
//! What polyglot-sql is told of the relations that a text of SQL reads.

use polyglot_sql::validation::ValidationSchema;
use serde_json::json;

use crate::shared::name::{Name, RelationName};

/// What is known of relations' names and columns, which the concept Catalog alone gives, and what
/// polyglot-sql is told of it.
pub trait Known: Sync {
    /// The relation as it is known, and its columns, if they are known.
    fn get(&self, relation: &RelationName) -> Option<(&RelationName, &[Name])>;

    /// The relation as the last statement that counts for it spells it, and the columns that
    /// these statements name, whether they agree or not.
    fn named(&self, relation: &RelationName) -> Option<(&RelationName, &[Name])>;

    /// What the engine is told of the known relations among `relations`: each under its
    /// parts, quoted, and under its full name, which a `*` in a CTE needs, with its
    /// columns, each quoted as its parts are.
    fn schema(&self, relations: &[RelationName]) -> ValidationSchema {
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
}
