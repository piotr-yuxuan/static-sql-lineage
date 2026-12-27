// SPDX-License-Identifier: EUPL-1.2
//! What polyglot-sql is asked by the rules of the product that a text of SQL is written for.

use polyglot_sql::expressions::{Expression, Identifier, Literal, TableRef, UseKind};
use polyglot_sql::guard::enforce_input;
use polyglot_sql::parser::{Parser, ParserConfig};
use polyglot_sql::{DialectType, Error, Token, TokenType, generate};

use crate::engine::workaround;
use crate::shared::name::{Name, RelationName};

/// The rules by which one product reads SQL, which the concept Dialect alone gives, and what
/// polyglot-sql makes of a text under them.
pub trait Grammar: Sync {
    /// The product as polyglot-sql names it.
    fn polyglot(&self) -> DialectType;

    /// The name that `text` spells, read alone as one identifier.
    fn name_spelled(&self, text: &str) -> Result<Name, String>;

    /// The name whose text is `text`, spelled as the product quotes it.
    fn name_quoted(&self, text: &str) -> Option<Name> {
        let quoted = Expression::Identifier(Identifier::quoted(text));
        self.name_spelled(&self.generated(&quoted).ok()?).ok()
    }

    /// The name of `identifier`, parsed from `sql`; none for one that the parser made.
    fn name_of(&self, identifier: &Identifier, sql: &[char]) -> Option<Name>;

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

    /// Whether a CTE may read one that is after it, under `RECURSIVE`.
    fn reads_later_ctes(&self) -> bool;

    /// Whether `word`, unquoted, means something of the language even where a column has this name.
    fn reserves(&self, word: &str) -> bool;

    /// Whether `ARRAY[...]` makes an array, and is no element of a column of this name.
    fn makes_arrays(&self) -> bool;

    /// Whether `x -> y` in the arguments of a function is a function of `x`, and no path into its value.
    fn takes_lambdas(&self) -> bool;

    /// Whether `function`, in a select list, gives a row for each element of what it reads.
    fn repeats_rows(&self, function: &str) -> bool;

    /// Whether the columns of `function`, in a `FROM`, are all computed from its arguments; one of a schema is the
    /// user's own, whatever its last part.
    fn computes_rows(&self, function: &str) -> bool;

    /// Whether `function`, of `count` arguments, an item of a select list, gives several columns, or may, `named` by
    /// one alias or not.
    fn gives_several(&self, function: &str, count: usize, named: bool) -> bool;

    /// Whether `COLUMNS(...)` stands for the columns that its argument chooses.
    fn chooses_columns(&self) -> bool;

    /// Whether `IDENTIFIER('...')` is what the text in it names.
    fn names_by_text(&self) -> bool;

    /// Whether `$name` is a column that the definition of a table alone tells, and no parameter.
    fn told_by_table(&self, name: &str) -> bool;

    /// Whether the first of the `count` arguments of `function` is a word, as a part of a date or a type, and no
    /// column.
    fn opens_by_word(&self, function: &str, count: usize) -> bool;

    /// Whether `name`, after that of a sequence, is a number of this sequence.
    fn is_of_sequence(&self, name: &str) -> bool;

    /// Whether `@ a` is the absolute value of `a`, which the parser reads as a variable.
    fn takes_absolute(&self) -> bool;

    /// Whether a derived table may read what stands before it without the word `LATERAL`.
    fn lateral_unmarked(&self) -> bool;

    /// Whether a script holds batches, and statements that need no `;` between them.
    fn batches(&self) -> bool;

    /// Whether the product's documentation says in which order the columns of a pivot and of an unpivot come.
    fn tells_pivot_order(&self) -> bool;

    /// Whether a pivot or an unpivot after a join reads the whole join.
    fn pivots_joins(&self) -> bool;

    /// Whether the columns of a source that have one name are told apart by a number after it.
    fn numbers_names(&self) -> bool;

    /// Whether a name that a key merged by a join and a column of another source have means this key.
    fn prefers_merged_keys(&self) -> bool;

    /// Whether a statement that contributes to a target that has the name of one of its CTEs or derived tables writes
    /// through it.
    fn writes_through_queries(&self) -> bool;

    /// The names by which what a statement gives back calls the rows of its target, besides that of the target.
    fn returned_aliases(&self) -> &'static [&'static str];

    /// `MINUS`, where the product gives it as `EXCEPT`, else none.
    fn minus(&self) -> Option<&'static str>;

    /// polyglot-sql's tokens of `text`, each `MINUS` as [`workaround::minus_as_a_name`] gives it.
    fn tokens(&self, text: &str) -> Result<Vec<Token>, Error> {
        let mut tokens = polyglot_sql::Dialect::get(self.polyglot()).tokenize(text)?;
        workaround::minus_as_a_name(&mut tokens, self.minus());
        Ok(tokens)
    }

    /// The tree of `text`, one statement, no longer than the engine takes.
    fn parse(&self, text: &str) -> Result<Expression, Error> {
        enforce_input(text, &ParserConfig::default().complexity_guard)?;
        self.parse_tokens(self.tokens(text)?, text)
    }

    /// The tree of `tokens`, one statement, those of `text` or others at their places, parsed as
    /// [`workaround::with_ended_if`] has them.
    fn parse_tokens(&self, tokens: Vec<Token>, text: &str) -> Result<Expression, Error> {
        let config = ParserConfig { dialect: Some(self.polyglot()), ..ParserConfig::default() };
        let parse = |tokens| Parser::with_source(tokens, config, text.to_string()).parse();
        let mut trees = workaround::with_ended_if(tokens, self.polyglot(), parse)?;
        match trees.len() {
            1 => Ok(trees.remove(0)),
            // As the engine's own `parse_one` refuses it.
            count => Err(Error::parse(format!("Expected 1 statement, found {count}"), 0, 0, 0, 0)),
        }
    }

    /// The text that polyglot-sql writes for `tree`.
    fn generated(&self, tree: &Expression) -> Result<String, Error> {
        generate(tree, self.polyglot())
    }

    /// The name that `text` spells, which the parser keeps without its quotes, and whether it was `quoted`.
    fn name_kept(&self, text: &str, quoted: bool) -> Option<Name> {
        if quoted { self.name_quoted(text) } else { self.name_spelled(text).ok() }
    }

    /// The name that `text`, which is not written as a name, gives: as it is or, where it does not read so, quoted.
    fn name_said(&self, text: &str) -> Option<Name> {
        self.name_kept(text, false).or_else(|| self.name_kept(text, true))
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

/// The parts of the name of `table`, the outermost first.
pub fn parts_of(table: &TableRef) -> impl Iterator<Item = &Identifier> {
    table.catalog.iter().chain(&table.schema).chain([&table.name])
}

/// The text of `node`, where it is a text or a number written as it is.
pub fn literal(node: &Expression) -> Option<&str> {
    let Expression::Literal(literal) = node else { return None };
    if let Literal::String(text) | Literal::Number(text) = &**literal { Some(text) } else { None }
}
