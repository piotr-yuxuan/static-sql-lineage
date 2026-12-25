// SPDX-License-Identifier: EUPL-1.2
//! The names of relations and of their columns: SQL text under the dialect.

use std::collections::HashSet;
use std::fmt;
use std::hash::{Hash, Hasher};

use polyglot_sql::expressions::{Expression, Identifier, Literal, TableRef, UseKind};
use polyglot_sql::optimizer::normalize_identifiers::normalize_identifier;
use polyglot_sql::{generate, parse_one};
use serde::{Deserialize, Serialize, Serializer};

use crate::dialect::Dialect;

/// One identifier as SQL text under the dialect: its spelling, its text unquoted, and
/// its form normalized by the dialect's rules, on which equality is.
#[derive(Clone, Debug)]
pub struct Name {
    spelling: String,
    text: String,
    normalized: String,
}

impl Name {
    /// The name that `text` spells, read alone as one identifier.
    pub fn read(text: &str, dialect: Dialect) -> Result<Name, String> {
        let parts = RelationName::read(text, dialect, &[]).map(|relation| relation.parts);
        match parts.as_deref() {
            Ok([name]) => Ok(name.clone()),
            _ => Err(format!("{text:?} is not one identifier")),
        }
    }

    /// The name of `identifier`, parsed from `sql`, spelled as `sql` spells it, but a string
    /// read as a name in T-SQL, as `'x'` in `a as 'x'`, spelled as T-SQL quotes the string's
    /// text, `[x]`, as SQL Server names such a column by that text; none for an identifier
    /// that the parser made rather than read.
    pub fn of(identifier: &Identifier, sql: &[char], dialect: Dialect) -> Option<Name> {
        let span = identifier.span?;
        let spelling: String = sql.get(span.start..span.end)?.iter().collect();
        if dialect == Dialect::Tsql && spelling.starts_with('\'') {
            let named = Expression::Identifier(Identifier::quoted(identifier.name.clone()));
            return Name::read(&generate(&named, dialect.polyglot()).ok()?, dialect).ok();
        }
        Some(Name {
            spelling,
            text: identifier.name.clone(),
            normalized: normalize_identifier(identifier.clone(), dialect.strategy()).name,
        })
    }

    /// The name that `value`, a value of a pivot's `IN` parsed from `sql`, gives the pivot's
    /// column, `aggregate` its aggregate, as Snowflake names it: the value's alias, else a
    /// string's text, its quotes included, as `"'Q1'"` for `'Q1'`; and in T-SQL as SQL Server
    /// names it, by its identifier, as `[2020]`. None for an aggregate with an alias, which
    /// Snowflake adds to each value's text inside its quotes in a case that it does not state,
    /// for a string holding a single quote, whose name no document states, and for any other
    /// value.
    pub fn of_pivot_value(value: &Expression, aggregate: &Expression, sql: &[char], dialect: Dialect) -> Option<Name> {
        if matches!(aggregate, Expression::Alias(_)) {
            return None;
        }
        match value {
            Expression::Column(column) if dialect == Dialect::Tsql => Name::of(&column.name, sql, dialect),
            Expression::PivotAlias(alias) => {
                let Expression::Column(column) = &alias.alias else { return None };
                Name::of(&column.name, sql, dialect)
            }
            Expression::Literal(literal) => {
                let Literal::String(text) = literal.as_ref() else { return None };
                if text.contains("'") {
                    return None;
                }
                let quoted = format!("\"'{}'\"", text.replace("\"", "\"\""));
                Name::read(&quoted, dialect).ok()
            }
            _ => None,
        }
    }

    /// Whether the engine's text for a name, which drops quotes, is this name's: the one
    /// rule that ignores case, for the engine's reports alone.
    pub fn reported_as(&self, text: &str) -> bool {
        self.text.to_lowercase() == text.to_lowercase()
    }

    /// Whether `other` is another name under the dialect, although the engine, folding case,
    /// takes its text for this one's.
    pub fn apart_by_case(&self, other: &Name) -> bool {
        apart_by_case(self, other, Name::reported_as, &other.text)
    }

    /// Whether this name's text matches `pattern` as the engine matches a `*`'s `ILIKE`: `%`
    /// any text, `_` one character, `\` the next one as it is, case ignored. It follows
    /// `star_ilike_matches` of polyglot-sql 0.14.6 (MIT), private there, which an upgrade
    /// of the engine reads again.
    pub fn ilike(&self, pattern: &str) -> bool {
        let text: Vec<char> = self.text.to_lowercase().chars().collect();
        // Whether the pattern read so far matches the first `at` characters, for each `at`.
        let mut matches: Vec<bool> = (0..=text.len()).map(|at| at == 0).collect();
        let mut pattern = pattern.to_lowercase().chars().collect::<Vec<_>>().into_iter();
        while let Some(token) = pattern.next() {
            if token == '%' {
                (1..matches.len()).for_each(|at| matches[at] |= matches[at - 1]);
                continue;
            }
            let literal = match token {
                '\\' => pattern.next().or(Some(token)),
                '_' => None,
                token => Some(token),
            };
            for at in (1..matches.len()).rev() {
                matches[at] = matches[at - 1] && literal.is_none_or(|literal| literal == text[at - 1]);
            }
            matches[0] = false;
        }
        matches[text.len()]
    }

    /// Whether `one` and `other`, two identifiers parsed from `sql`, are one name under the
    /// dialect; never when either is one that the parser made rather than read.
    pub fn same(one: &Identifier, other: &Identifier, sql: &[char], dialect: Dialect) -> bool {
        Name::of(one, sql, dialect).is_some_and(|one| Name::of(other, sql, dialect) == Some(one))
    }

    /// The normalized form, quoted, so that the engine keeps it as it is.
    pub fn quoted(&self) -> String {
        format!("\"{}\"", self.normalized.replace('"', "\"\""))
    }
}

/// Equality and hashing of `$type` on its field `$key`, and its display and serialization
/// as its spelling.
macro_rules! spelled {
    ($type:ident, $key:ident) => {
        impl PartialEq for $type {
            fn eq(&self, other: &$type) -> bool {
                self.$key == other.$key
            }
        }

        impl Eq for $type {}

        impl Hash for $type {
            fn hash<H: Hasher>(&self, state: &mut H) {
                self.$key.hash(state);
            }
        }

        impl fmt::Display for $type {
            fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str(&self.spelling)
            }
        }

        impl Serialize for $type {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }
    };
}

spelled!(Name, normalized);

/// The name of a relation, of one to three parts: its spelling, its parts as written,
/// and its parts completed by the request's defaults, on which equality is.
#[derive(Clone, Debug)]
pub struct RelationName {
    spelling: String,
    text: String,
    parts: Vec<Name>,
}

impl RelationName {
    /// The relation that `text` names, a bare name read as the table of
    /// `SELECT * FROM <text>`, with no text outside its parts.
    pub fn read(text: &str, dialect: Dialect, defaults: &[Name]) -> Result<RelationName, String> {
        let sql = format!("SELECT * FROM {text}");
        let refused = || format!("{text:?} is not a bare name");
        let Ok(Expression::Select(select)) = parse_one(&sql, dialect.polyglot()) else { return Err(refused()) };
        let Some(Expression::Table(table)) = select.from.as_ref().and_then(|from| from.expressions.first()) else {
            return Err(refused());
        };
        let chars: Vec<char> = sql.chars().collect();
        RelationName::of(table, &chars, dialect, defaults)
            .filter(|relation| relation.spelling == text)
            .ok_or_else(refused)
    }

    /// The relation that `table`, parsed from `sql`, names, its missing schema then its
    /// missing database taken from `defaults`, the names that complete a name of one
    /// part, outermost first.
    pub fn of(table: &TableRef, sql: &[char], dialect: Dialect, defaults: &[Name]) -> Option<RelationName> {
        let written: Vec<Name> = [table.catalog.as_ref(), table.schema.as_ref(), Some(&table.name)]
            .into_iter()
            .flatten()
            .map(|part| Name::of(part, sql, dialect))
            .collect::<Option<_>>()?;
        let spelling = written.iter().map(|name| name.spelling.as_str()).collect::<Vec<_>>().join(".");
        let text = RelationName::reported(table);
        let missing = defaults.len().saturating_sub(written.len() - 1);
        Some(RelationName { spelling, text, parts: defaults[..missing].iter().cloned().chain(written).collect() })
    }

    /// The text by which the engine reports `table`: its parts, unquoted, joined by dots.
    pub fn reported(table: &TableRef) -> String {
        let parts = [&table.catalog, &table.schema].into_iter().flatten().chain([&table.name]);
        parts.map(|part| part.name.as_str()).collect::<Vec<_>>().join(".")
    }

    /// Whether the engine's text for a relation is this name's parts as written, by the
    /// rule of [`Name::reported_as`].
    pub fn reported_as(&self, text: &str) -> bool {
        self.text.to_lowercase() == text.to_lowercase()
    }

    /// Whether `other` is another relation under the dialect, although the engine, folding
    /// case, takes its text for this one's.
    pub fn apart_by_case(&self, other: &RelationName) -> bool {
        apart_by_case(self, other, RelationName::reported_as, &other.text)
    }

    /// The parts, completed, each as [`Name::quoted`] gives it.
    pub fn quoted(&self) -> Vec<String> {
        self.parts.iter().map(Name::quoted).collect()
    }
}

spelled!(RelationName, parts);

/// The request's default database and schema, as it gives them.
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Defaults {
    database: Option<String>,
    schema: Option<String>,
}

impl Defaults {
    /// The defaults that a command gives, `database` and `schema`, spelled as SQL text: a
    /// database without a schema takes the dialect's usual schema.
    pub fn given(database: Option<String>, schema: Option<String>, dialect: Dialect) -> Defaults {
        let schema = schema.or_else(|| database.as_ref().map(|_| dialect.default_schema().to_string()));
        Defaults { database, schema }
    }

    /// The defaults after a `USE` of `kind` that names `parts`, each spelled as SQL text: a
    /// schema alone keeps the database; a database takes its schema, or the dialect's usual
    /// one. In Databricks, a `USE` of no kind or of a database is one of a schema, and one of
    /// a catalog is one of a database. None for a `USE` of anything else, such as a role, or
    /// of a name that does not read.
    pub fn after_use(&self, kind: Option<UseKind>, parts: &[String], dialect: Dialect) -> Option<Defaults> {
        let kind = match (dialect, kind) {
            (Dialect::Databricks, None | Some(UseKind::Database)) => Some(UseKind::Schema),
            (Dialect::Databricks, Some(UseKind::Catalog)) => Some(UseKind::Database),
            (_, kind) => kind,
        };
        let used = match (kind, parts) {
            (Some(UseKind::Schema), [schema]) => {
                Defaults { database: self.database.clone(), schema: Some(schema.clone()) }
            }
            (None | Some(UseKind::Database | UseKind::Schema), [database, schema @ ..]) if schema.len() < 2 => {
                Defaults::given(Some(database.clone()), schema.first().cloned(), dialect)
            }
            _ => return None,
        };
        used.read(dialect).ok().map(|_| used)
    }

    /// The names that complete a name of one part, outermost first.
    pub fn read(&self, dialect: Dialect) -> Result<Vec<Name>, String> {
        if self.database.is_some() && self.schema.is_none() {
            return Err("the default database has no default schema".to_string());
        }
        [&self.database, &self.schema].into_iter().flatten().map(|text| Name::read(text, dialect)).collect()
    }
}

/// Whether `one` and `other`, two names of one type, differ under the dialect although
/// `reported_as`, the engine's rule for that type, takes `text`, `other`'s text, for `one`.
fn apart_by_case<T: PartialEq>(one: &T, other: &T, reported_as: fn(&T, &str) -> bool, text: &str) -> bool {
    one != other && reported_as(one, text)
}

/// The first of `items` that an earlier one equals.
pub fn repeated<T: Eq + Hash + Copy>(items: impl IntoIterator<Item = T>) -> Option<T> {
    let mut seen = HashSet::new();
    items.into_iter().find(|item| !seen.insert(*item))
}

/// Each of `items` that no earlier one equals, in their order.
pub fn unrepeated<T: Eq + Hash + Copy>(items: impl IntoIterator<Item = T>) -> impl Iterator<Item = T> {
    let mut seen = HashSet::new();
    items.into_iter().filter(move |item| seen.insert(*item))
}

/// The text of `items`, such as names, each as it displays, separated by `, `.
pub fn listing(items: impl IntoIterator<Item = impl fmt::Display>) -> String {
    items.into_iter().map(|item| item.to_string()).collect::<Vec<_>>().join(", ")
}

/// `text`, such as polyglot-sql's message, on one line, each run of white space one space.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `table`, parsed from `sql`, names the CTE `alias` rather than a relation: a
/// name of one part, the CTE's under the dialect.
pub fn names_cte(table: &TableRef, alias: &Identifier, sql: &[char], dialect: Dialect) -> bool {
    of_one_part(table) && Name::same(alias, &table.name, sql, dialect)
}

/// Whether `table` is a name of one part, as a CTE's is.
pub fn of_one_part(table: &TableRef) -> bool {
    table.schema.is_none() && table.catalog.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ilike_matches_as_the_engine_does() {
        let name = Name::read("name", Dialect::Snowflake).expect("one identifier");
        let patterns = [("N_ME", true), ("%a%e", true), ("n%", true), ("N_E", false), ("I%", false), ("n\\_me", false)];
        for (pattern, matches) in patterns {
            assert_eq!(name.ilike(pattern), matches, "{pattern}");
        }
        // An escaped `_` is the character itself, which `n_me` has and `name` has not.
        assert!(Name::read("n_me", Dialect::Snowflake).expect("one identifier").ilike("n\\_me"));
    }
}
