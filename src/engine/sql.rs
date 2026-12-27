// SPDX-License-Identifier: EUPL-1.2
//! A text of SQL with what its names are read under.

use polyglot_sql::ExpressionWalk;
use polyglot_sql::expressions::{Expression, Function, Identifier, Star, TableRef};

use crate::engine::grammar::{Grammar, literal, parts_of};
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

/// The columns that a value in an expression chooses.
pub enum Chosen<'e> {
    /// Those that a `*` lists.
    Star(&'e Star),
    /// Those of these names, each its parts.
    Named(Vec<Vec<Name>>),
    /// Those whose names a pattern or a condition matches.
    Matched,
    /// One that only a value, or the definition of a table, tells.
    Untold,
}

impl Chosen<'_> {
    /// Whether they may be several.
    pub fn is_several(&self) -> bool {
        !matches!(self, Chosen::Named(names) if names.len() == 1)
    }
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
            Some(text) => self.parts_spelled(text),
            None => self.parts(node)?.into_iter().map(|part| self.name(part)).collect(),
        }
    }

    /// The name that `table`, parsed from this text, writes where it is of one part, as that of a CTE is.
    pub fn name_alone(&self, table: &TableRef) -> Option<Name> {
        self.name(&table.name).filter(|_| parts_of(table).count() == 1)
    }

    /// Whether `function`, called on a text, is what this text names.
    pub fn identifies(&self, function: &str) -> bool {
        function.eq_ignore_ascii_case("identifier") && self.dialect.names_by_text()
    }

    /// The names of the parts of the name that `text` spells, if it is one.
    pub fn parts_spelled(&self, text: &str) -> Option<Vec<Name>> {
        Some(self.dialect.relation_spelled(text, &[]).ok()?.parts().to_vec())
    }

    /// The parts of the name that `node` is, as the parser reads them; none where it is none.
    pub fn parts<'e>(&self, node: &'e Expression) -> Option<Vec<&'e Identifier>> {
        Some(match node {
            Expression::Identifier(identifier) => vec![identifier],
            Expression::Column(column) => column.table.iter().chain([&column.name]).collect(),
            Expression::Table(table) => parts_of(table).collect(),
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
            Expression::Column(column) => column.table.is_some() || !self.reserved(&column.name),
            Expression::Dot(_) => true,
            Expression::Table(_) => self.dialect.navigates(),
            Expression::Parameter(parameter) => self.dialect.counts_columns() && parameter.index.is_some(),
            _ => false,
        }
    }

    /// Whether `name`, which the parser reads as that of a column, is none: a word that the dialect reserves,
    /// `DEFAULT`, or a variable, as T-SQL's `@n`.
    pub fn reserved(&self, name: &Identifier) -> bool {
        let (text, dialect) = (&name.name, self.dialect);
        !name.quoted && (text.starts_with('@') || text.eq_ignore_ascii_case("default") || dialect.reserves(text))
    }

    /// The word that `node` is, a part of the language, as `interval` or `now`, unless a column has it for its
    /// name; none for one that the dialect reserves, nor for any other expression.
    pub fn word(&self, node: &Expression) -> Option<Name> {
        let word = match node {
            Expression::Identifier(word) => &word.name,
            Expression::Function(call) if call.no_parens && !self.dialect.reserves(&call.name) => &call.name,
            _ => return None,
        };
        self.dialect.name_spelled(word).ok()
    }

    /// The name of the function that `node` calls, one that may give rows, and how many arguments it takes.
    pub fn giving_rows(node: &Expression) -> Option<(&str, usize)> {
        match node {
            Expression::Function(call) => Some((&call.name, call.args.len())),
            Expression::Explode(_) => Some(("explode", 1)),
            Expression::ExplodeOuter(_) => Some(("explode_outer", 1)),
            Expression::Unnest(_) => Some(("unnest", 1)),
            _ => None,
        }
    }

    /// Whether `node` calls a function that gives a row for each element of what it reads, in a select list.
    pub fn repeats_rows(&self, node: &Expression) -> bool {
        Sql::giving_rows(node).is_some_and(|(function, _)| self.dialect.repeats_rows(function))
    }

    /// Whether `item`, of a select list and no `*`, may stand for several columns, which nothing here counts: the
    /// fields of a value, `(a).*`; what a function gives; or an expression for each column that `COLUMNS` chooses.
    pub fn spreads(&self, item: &Expression) -> bool {
        let (item, named) = match item {
            Expression::Alias(alias) => (&alias.this, !alias.alias.name.is_empty()),
            _ => (item, false),
        };
        let gives = |(function, count)| self.dialect.gives_several(function, count, named);
        matches!(item, Expression::Dot(path) if path.field.name == "*")
            || Sql::giving_rows(item).is_some_and(gives)
            || self.repeated(item).next().is_some()
    }

    /// The choices of several columns in `item`, of a select list, that make it stand for a column each, as DuckDB's
    /// `COLUMNS` does, but where `*` unpacks it into the arguments of a function.
    pub fn repeated<'e>(&self, item: &'e Expression) -> impl Iterator<Item = Chosen<'e>> {
        let unpacked = |node: &Expression| matches!(node, Expression::Columns(columns) if columns.unpack.is_some());
        let nodes = item.dfs().filter(move |node| self.dialect.chooses_columns() && !unpacked(node));
        nodes.filter_map(|node| self.chosen(node)).filter(Chosen::is_several)
    }

    /// The columns that a value in `node` chooses: those of DuckDB's `COLUMNS`, of the `IDENTIFIER` of a text, or
    /// the one that only the definition of its table tells; none for any other expression.
    pub fn chosen<'e>(&self, node: &'e Expression) -> Option<Chosen<'e>> {
        match node {
            Expression::Columns(columns) => Some(self.listed(&columns.this)),
            Expression::Function(call) if let [argument] = &call.args[..] => self.chosen_by(&call.name, argument),
            Expression::Parameter(told) => self.dialect.told_by_table(told.name.as_deref()?).then_some(Chosen::Untold),
            _ => None,
        }
    }

    /// The columns that `argument`, that of the function `function`, chooses, if it does.
    pub fn chosen_by<'e>(&self, function: &str, argument: &'e Expression) -> Option<Chosen<'e>> {
        let is = |name: &str| function.eq_ignore_ascii_case(name);
        if is("columns") && self.dialect.chooses_columns() {
            return Some(self.listed(argument));
        }
        if !self.identifies(function) {
            return None;
        }
        let parts = literal(argument).and_then(|text| self.parts_spelled(text));
        Some(parts.map_or(Chosen::Untold, |parts| Chosen::Named(vec![parts])))
    }

    /// The arguments of `call`, but for a first one that is no expression: a word that its function takes there,
    /// or the `*` of T-SQL's `count_big(*)`.
    pub fn arguments<'e>(&self, call: &'e Function) -> &'e [Expression] {
        let counts = call.name.eq_ignore_ascii_case("count_big") && matches!(call.args[..], [Expression::Star(_)]);
        let opens = counts || self.dialect.opens_by_word(&call.name, call.args.len());
        &call.args[usize::from(opens)..]
    }

    /// The columns that `argument`, that of DuckDB's `COLUMNS`, chooses: those of a `*`, or of a list of names.
    pub fn listed<'e>(&self, argument: &'e Expression) -> Chosen<'e> {
        match argument {
            Expression::Star(star) => Chosen::Star(star),
            Expression::ArrayFunc(list) => {
                let named = list.expressions.iter().map(|name| Some(vec![self.dialect.name_quoted(literal(name)?)?]));
                named.collect::<Option<_>>().map_or(Chosen::Matched, Chosen::Named)
            }
            _ => Chosen::Matched,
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
