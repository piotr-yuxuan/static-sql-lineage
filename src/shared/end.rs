// SPDX-License-Identifier: EUPL-1.2
//! A column of a relation, by their names.

use std::fmt;

use serde::Serialize;

use crate::shared::name::{Name, RelationName};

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
    /// The ends of `columns`, columns of `relation`, in their order.
    pub fn of_columns<'a>(relation: &RelationName, columns: impl IntoIterator<Item = &'a Name>) -> Vec<End> {
        columns.into_iter().map(|column| End { relation: relation.clone(), column: column.clone() }).collect()
    }

    /// The spellings of its relation and of its column, by which ends are ordered.
    pub fn key(&self) -> (String, String) {
        (self.relation.to_string(), self.column.to_string())
    }
}
