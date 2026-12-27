// SPDX-License-Identifier: EUPL-1.2
//! A text of SQL with what its names are read under.

use polyglot_sql::expressions::{Expression, Identifier, TableRef};

use crate::engine::grammar::Grammar;
use crate::engine::known::Known;
use crate::engine::workaround;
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

    /// The names of the parts of `node`, a column that its relation's name, of one part or more, may
    /// qualify, or a path into its value, as Redshift may write as a table; none for any other expression.
    pub fn path(&self, node: &Expression) -> Option<Vec<Name>> {
        match workaround::path_in_one_name(node) {
            Some(text) => Some(self.dialect.relation_spelled(text, &[]).ok()?.parts().to_vec()),
            None => self.parts(node)?.into_iter().map(|part| self.name(part)).collect(),
        }
    }

    /// The parts of the name that `node` is, as the parser reads them; none where it is none.
    pub fn parts<'e>(&self, node: &'e Expression) -> Option<Vec<&'e Identifier>> {
        Some(match node {
            Expression::Identifier(identifier) => vec![identifier],
            Expression::Column(column) => column.table.iter().chain([&column.name]).collect(),
            Expression::Table(table) => table.catalog.iter().chain(&table.schema).chain([&table.name]).collect(),
            Expression::Dot(dot) => {
                let mut parts = self.parts(&dot.this)?;
                parts.push(&dot.field);
                parts
            }
            Expression::Paren(paren) => return self.parts(&paren.this),
            _ => return None,
        })
    }

    /// Whether `node` is read as a name: of a column, by its name or, where the dialect counts them, by its
    /// place; or of a path into a value, as Redshift may write as a table.
    pub fn names(&self, node: &Expression) -> bool {
        match node {
            Expression::Column(_) | Expression::Dot(_) => true,
            Expression::Table(_) => self.dialect.navigates(),
            Expression::Parameter(_) => self.dialect.counts_columns(),
            _ => false,
        }
    }

    /// The place, from 1, by which `node`, a name, says a column, as `s.$2` does, and the source that qualifies
    /// it, if any; none where it says it by its name.
    pub fn place<'e>(&self, node: &'e Expression) -> Option<(Option<&'e Identifier>, usize)> {
        match node {
            Expression::Parameter(parameter) => Some((None, usize::try_from(parameter.index?).ok()?)),
            Expression::Column(column) if !column.name.quoted => {
                Some((column.table.as_ref(), column.name.name.strip_prefix('$')?.parse().ok()?))
            }
            _ => None,
        }
    }

    /// The name of the function that `call` calls, as this text writes it before its alias, which stands at
    /// `alias`, if it has one; none for what is no call.
    pub fn called(&self, call: &Expression, alias: Option<usize>) -> Option<String> {
        if let Expression::Function(function) = call {
            return Some(workaround::name_written(&function.name, self, alias));
        }
        let text = self.dialect.generated(call).ok()?;
        let (name, _) = text.split_once('(')?;
        let named = !name.is_empty() && name.chars().all(|letter| letter.is_alphanumeric() || "_.".contains(letter));
        named.then(|| name.to_lowercase())
    }

    /// The relation as the catalog knows it, and its columns, if it knows them.
    pub fn columns(&self, relation: &RelationName) -> Option<(&'a RelationName, &'a [Name])> {
        self.catalog?.get(relation)
    }
}
