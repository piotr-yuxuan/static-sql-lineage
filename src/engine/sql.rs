// SPDX-License-Identifier: EUPL-1.2
//! A text of SQL with what its names are read under.

use polyglot_sql::expressions::{Expression, Identifier, TableRef};

use crate::engine::grammar::{Grammar, literal};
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

    /// The names of the parts of `node`, a column that its relation's name, of one part or more, may
    /// qualify, a path into its value, as Redshift may write as a table, or a name that the parser keeps as a
    /// word; none for any other expression.
    pub fn path(&self, node: &Expression) -> Option<Vec<Name>> {
        let text = match node {
            Expression::Var(var) => &var.this,
            // Redshift's `o.items AS f AT i`, whose path the parser reads as one name.
            Expression::Column(column) if column.name.span.is_none() && column.name.name.contains('.') => {
                &column.name.name
            }
            _ => return self.parts(node)?.into_iter().map(|part| self.name(part)).collect(),
        };
        Some(self.dialect.relation_spelled(text, &[]).ok()?.parts().to_vec())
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

    /// The name that the parser keeps as a word in `node`, and the other expressions that it holds; none where
    /// it keeps none so.
    pub fn worded<'e>(&self, node: &'e Expression) -> Option<(&'e str, Vec<&'e Expression>)> {
        match node {
            Expression::ConnectByRoot(root) => {
                let Expression::Var(var) = &root.this else { return None };
                Some((&var.this, Vec::new()))
            }
            Expression::JSONKeyValue(pair) => {
                let Expression::Var(var) = &*pair.this else { return None };
                Some((&var.this, vec![&*pair.expression]))
            }
            // PostgreSQL's `a[b:c]`, whose bounds the parser reads as a path into a value.
            Expression::Subscript(slice) if self.dialect.slices() => {
                let Expression::JSONExtract(path) = &slice.index else { return None };
                Some((literal(&path.expression)?, vec![&slice.this, &*path.this]))
            }
            _ => None,
        }
    }

    /// The name of the function that `call` calls, as this text writes it before its alias, which stands at
    /// `alias`, if it has one; none for what is no call.
    pub fn called(&self, call: &Expression, alias: Option<usize>) -> Option<String> {
        if let Expression::Function(function) = call {
            return Some(self.written(&function.name, alias));
        }
        let text = self.dialect.generated(call).ok()?;
        let (name, _) = text.split_once('(')?;
        let named = !name.is_empty() && name.chars().all(|letter| letter.is_alphanumeric() || "_.".contains(letter));
        named.then(|| name.to_lowercase())
    }

    /// `name`, that of a function as the engine reads it, as the tokens of this text write it before a `(`:
    /// the last time before `alias`, the offset of its alias, or the first time without one; `name` itself
    /// where none do.
    pub fn written(&self, name: &str, alias: Option<usize>) -> String {
        let (called, width) = (format!("{}(", name.to_lowercase()), 2 * name.split('.').count());
        let tokens = self.dialect.tokens(self.text).unwrap_or_default();
        let mut runs = tokens.windows(width).filter(|run| {
            let spelled: String = run.iter().map(|token| token.text.to_lowercase()).collect();
            alias.is_none_or(|alias| run[width - 1].span.end <= alias) && spelled == called
        });
        let run = if alias.is_some() { runs.next_back() } else { runs.next() };
        let Some(run) = run else { return name.to_string() };
        self.chars[run[0].span.start..run[width - 2].span.end].iter().collect()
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
