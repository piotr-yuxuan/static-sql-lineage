// SPDX-License-Identifier: EUPL-1.2
//! What polyglot-sql is asked by the rules of the product that a text of SQL is written for.

use polyglot_sql::expressions::{Expression, Identifier, Literal, TableRef, UseKind};
use polyglot_sql::optimizer::normalize_identifiers::{NormalizationStrategy, normalize_identifier};
use polyglot_sql::parser::{Parser, ParserConfig};
use polyglot_sql::{DialectType, Error, Token, TokenType, generate, parse_one};

use crate::shared::name::{Name, RelationName};

/// The rules by which one product reads SQL, which the concept Dialect alone gives, and what
/// polyglot-sql makes of a text under them.
pub trait Grammar: Sync {
    /// The product as polyglot-sql names it.
    fn polyglot(&self) -> DialectType;

    /// The rule by which the case of a name is normalized.
    fn strategy(&self) -> NormalizationStrategy;

    /// The name that `text` spells, read alone as one identifier.
    fn name_spelled(&self, text: &str) -> Result<Name, String>;

    /// The name whose text is `text`, spelled as the product quotes it.
    fn name_quoted(&self, text: &str) -> Option<Name> {
        let quoted = Expression::Identifier(Identifier::quoted(text));
        self.name_spelled(&self.generated(&quoted).ok()?).ok()
    }

    /// The name of `identifier`, parsed from `sql`; none for one that the parser made.
    fn name_of(&self, identifier: &Identifier, sql: &[char]) -> Option<Name>;

    /// The name that `value`, a value of a pivot's `IN` parsed from `sql`, gives the pivot's
    /// column, `aggregate` its aggregate; none where the product does not say it.
    fn name_of_pivot_value(&self, value: &Expression, aggregate: &Expression, sql: &[char]) -> Option<Name>;

    /// The name that a pivot gives the column of `values`, one of each of its lists parsed from `sql`, and
    /// of `aggregate`, its only one where it stands `alone`; none where the product does not say it.
    fn name_of_pivoted(
        &self,
        values: &[&Expression],
        aggregate: Option<&Expression>,
        alone: bool,
        sql: &[char],
    ) -> Option<Name>;

    /// The name of the column at `at` of a list of `VALUES` that nothing names; none where it has none.
    fn name_of_value(&self, at: usize) -> Option<Name>;

    /// The relation that `text` names, a bare name completed by `defaults`.
    fn relation_spelled(&self, text: &str, defaults: &[Name]) -> Result<RelationName, String>;

    /// The relation that `table`, parsed from `sql`, names, completed by `defaults`.
    fn relation_of(&self, table: &TableRef, sql: &[char], defaults: &[Name]) -> Option<RelationName>;

    /// The defaults after a `USE` of `kind` that names `parts`, `defaults` before it.
    fn after_use(&self, defaults: &[Name], kind: Option<UseKind>, parts: &[String]) -> Option<Vec<Name>>;

    /// Whether a `*` over `USING` or `NATURAL` lists the keys that the join merges first.
    fn keys_first(&self) -> bool;

    /// Whether an expression may read the alias of an item of its select list, where no column has that
    /// name; an `ORDER BY` always may, and a `GROUP BY` as [`Grammar::groups_by_aliases`] says.
    fn reads_aliases(&self) -> bool;

    /// Whether a `GROUP BY` may read the alias of an item of the select list, where no column has that name.
    fn groups_by_aliases(&self) -> bool;

    /// Whether a CTE may read itself without `RECURSIVE`.
    fn recursive_unmarked(&self) -> bool;

    /// Whether a name in a `FROM` may walk into the value of a column of a source before it.
    fn navigates(&self) -> bool;

    /// Whether `a[b:c]` takes a slice of an array, and `b:c` is no path into a value.
    fn slices(&self) -> bool;

    /// Whether `$2` is the second column of what a query reads, and no parameter.
    fn counts_columns(&self) -> bool;

    /// Whether a script holds batches, and statements that need no `;` between them.
    fn batches(&self) -> bool;

    /// Whether the columns of a pivot and of an unpivot are told.
    fn pivots(&self) -> bool;

    /// Whether a pivot or an unpivot after a join reads the whole join.
    fn pivots_joins(&self) -> bool;

    /// `MINUS`, where the product gives it as `EXCEPT`, else none.
    fn minus(&self) -> Option<&'static str>;

    /// The form of the name of `identifier` under the product's rule for case.
    fn normalized(&self, identifier: &Identifier) -> String {
        normalize_identifier(identifier.clone(), self.strategy()).name
    }

    /// polyglot-sql's tokens of `text`.
    fn tokens(&self, text: &str) -> Result<Vec<Token>, Error> {
        polyglot_sql::Dialect::get(self.polyglot()).tokenize(text)
    }

    /// The tree of `text`, one statement.
    fn parse(&self, text: &str) -> Result<Expression, Error> {
        parse_one(text, self.polyglot())
    }

    /// The tree of `tokens`, one statement, those of `text` or others at their places.
    fn parse_tokens(&self, tokens: Vec<Token>, text: &str) -> Result<Expression, Error> {
        let config = ParserConfig { dialect: Some(self.polyglot()), ..ParserConfig::default() };
        let mut trees = Parser::with_source(tokens, config, text.to_string()).parse()?;
        // The engine's own refusal of a text that is not one statement.
        if trees.len() == 1 { Ok(trees.remove(0)) } else { self.parse(text) }
    }

    /// The text that polyglot-sql writes for `tree`.
    fn generated(&self, tree: &Expression) -> Result<String, Error> {
        generate(tree, self.polyglot())
    }

    /// The two sides of the last `.` of `named` outside its quoted names; none
    /// where it has none.
    fn parts(&self, named: &str) -> Option<(String, String)> {
        let tokens = self.tokens(named).unwrap_or_default();
        let dot = tokens.iter().rfind(|token| token.token_type == TokenType::Dot)?.span;
        let chars: Vec<char> = named.chars().collect();
        Some((chars[..dot.start].iter().collect(), chars[dot.end..].iter().collect()))
    }
}

/// The text of `node`, where it is a text or a number written as it is.
pub fn literal(node: &Expression) -> Option<&str> {
    let Expression::Literal(literal) = node else { return None };
    if let Literal::String(text) | Literal::Number(text) = &**literal { Some(text) } else { None }
}
