// SPDX-License-Identifier: EUPL-1.2
//! A text of SQL with what its names are read under.

use polyglot_sql::expressions::{Identifier, TableRef};

use crate::engine::grammar::Grammar;
use crate::engine::known::Known;
use crate::engine::naming::of_one_part;
use crate::shared::name::{Name, RelationName};

/// A text of SQL, a piece's or a statement's, and its characters; the dialect and the defaults
/// that its names are read under; and the catalog that it is read against, none where nobody asks
/// for the columns of a relation.
pub struct Sql<'a> {
    pub text: &'a str,
    pub chars: Vec<char>,
    pub dialect: &'a dyn Grammar,
    pub defaults: &'a [Name],
    pub catalog: Option<&'a dyn Known>,
}

impl<'a> Sql<'a> {
    /// The text `text`, read under `dialect` and `defaults`, against `catalog`.
    pub fn of(
        text: &'a str,
        dialect: &'a dyn Grammar,
        defaults: &'a [Name],
        catalog: Option<&'a dyn Known>,
    ) -> Sql<'a> {
        Sql { text, chars: text.chars().collect(), dialect, defaults, catalog }
    }

    /// The name of `identifier`, parsed from this text, as [`Grammar::name_of`] reads it.
    pub fn name(&self, identifier: &Identifier) -> Option<Name> {
        self.dialect.name_of(identifier, &self.chars)
    }

    /// The relation that `table`, parsed from this text, names, as [`Grammar::relation_of`] reads
    /// it.
    pub fn relation(&self, table: &TableRef) -> Option<RelationName> {
        self.dialect.relation_of(table, &self.chars, self.defaults)
    }

    /// Whether `one` and `other`, two identifiers parsed from this text, are one name under the
    /// dialect; never when either is one that the parser made rather than read.
    pub fn one_name(&self, one: &Identifier, other: &Identifier) -> bool {
        self.name(one).is_some_and(|one| self.name(other) == Some(one))
    }

    /// Whether `table`, parsed from this text, names the CTE `alias` rather than a relation: a
    /// name of one part, the CTE's under the dialect.
    pub fn names_cte(&self, table: &TableRef, alias: &Identifier) -> bool {
        of_one_part(table) && self.one_name(alias, &table.name)
    }

    /// The relation as the catalog knows it, and its columns, if it knows them.
    pub fn columns(&self, relation: &RelationName) -> Option<(&'a RelationName, &'a [Name])> {
        self.catalog?.get(relation)
    }
}
