// SPDX-License-Identifier: EUPL-1.2
//! The dialects of this build.

use polyglot_sql::DialectType;
use polyglot_sql::expressions::{Expression, Identifier, Literal, TableRef, UseKind};
use polyglot_sql::optimizer::normalize_identifiers::NormalizationStrategy;
use serde::{Deserialize, Serialize, Serializer};

use crate::engine::grammar::{Grammar, literal};
use crate::shared::name::{Name, RelationName};

/// A dialect of this build: the grammar, and the rules for quoting and case, under
/// which a request is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Snowflake,
    Tsql,
    Duckdb,
    Postgresql,
    Redshift,
    Databricks,
}

/// What sets a dialect apart: its name, as `--help` spells it; polyglot-sql's name for
/// it; its rule for the case of names, quoted or not; the schema of a database given without one;
/// whether a `*` over `USING` or `NATURAL` lists the keys that the join merges first; whether a
/// script holds batches; and whether the columns of a pivot are told.
struct Rules {
    name: &'static str,
    polyglot: DialectType,
    case: NormalizationStrategy,
    schema: &'static str,
    keys_first: bool,
    batches: bool,
    pivots: bool,
}

impl Dialect {
    /// The alias of `value`, one of a pivot's, else its own text; none for what is no text and no number.
    pub fn text_of_pivoted(value: &Expression) -> Option<&str> {
        let Expression::PivotAlias(alias) = value else { return literal(value) };
        match &alias.alias {
            Expression::Column(column) => Some(&column.name.name),
            Expression::Identifier(identifier) => Some(&identifier.name),
            _ => None,
        }
    }

    /// What the names that a pivot gives take of the alias of `aggregate`, its only one where it is `alone`:
    /// DuckDB always adds it (run), Databricks beside another aggregate alone; none where nobody can tell the
    /// name, as of another aggregate without an alias, whose name is its own text, or of one with an alias in
    /// Redshift, whose documentation does not say it.
    pub fn alias_in_pivot<'e>(&self, aggregate: Option<&'e Expression>, alone: bool) -> Option<Option<&'e str>> {
        let alias = if let Some(Expression::Alias(alias)) = aggregate { Some(&*alias.alias.name) } else { None };
        match (self, alias) {
            (Dialect::Postgresql, _) | (Dialect::Redshift, Some(_)) => None,
            (Dialect::Databricks, _) if alone => Some(None),
            (_, None) if !alone => None,
            _ => Some(alias),
        }
    }

    /// The dialects whose Cargo feature is on, in a fixed order.  polyglot-sql parses
    /// every dialect's name whatever its features, and silently treats one left out as
    /// generic, so this alone says which dialects are built.
    pub fn built() -> Vec<Dialect> {
        [
            (cfg!(feature = "snowflake"), Dialect::Snowflake),
            (cfg!(feature = "tsql"), Dialect::Tsql),
            (cfg!(feature = "duckdb"), Dialect::Duckdb),
            (cfg!(feature = "postgresql"), Dialect::Postgresql),
            (cfg!(feature = "redshift"), Dialect::Redshift),
            (cfg!(feature = "databricks"), Dialect::Databricks),
        ]
        .into_iter()
        .filter_map(|(built, dialect)| built.then_some(dialect))
        .collect()
    }

    /// The row of this dialect's rules. Each rule for case is the one that the Dialect entry
    /// states: SQL Server's is that of its default collation, where polyglot-sql's rule for T-SQL
    /// keeps a delimited name's case (row `tsql_ignores_case` of `tests/engine.rs`).
    fn rules(self) -> Rules {
        use NormalizationStrategy as Case;
        // Name, polyglot-sql's name, case, default schema, keys first.
        let rules = |name, polyglot, case, schema, keys_first| {
            let (batches, pivots) = (false, false);
            Rules { name, polyglot, case, schema, keys_first, batches, pivots }
        };
        match self {
            Dialect::Snowflake => {
                Rules { pivots: true, ..rules("snowflake", DialectType::Snowflake, Case::Uppercase, "PUBLIC", true) }
            }
            Dialect::Tsql => {
                Rules { batches: true, ..rules("tsql", DialectType::TSQL, Case::CaseInsensitive, "dbo", false) }
            }
            Dialect::Duckdb => rules("duckdb", DialectType::DuckDB, Case::CaseInsensitive, "main", false),
            Dialect::Postgresql => rules("postgresql", DialectType::PostgreSQL, Case::Lowercase, "public", true),
            // Redshift's documentation says nothing of the order of a `*` over `USING`: the
            // SQL standard's, for a joined table, puts the merged keys first, as PostgreSQL does.
            Dialect::Redshift => rules("redshift", DialectType::Redshift, Case::CaseInsensitive, "public", true),
            Dialect::Databricks => rules("databricks", DialectType::Databricks, Case::CaseInsensitive, "default", true),
        }
    }

    /// The dialect's name, as `--help` spells it.
    pub fn name(self) -> &'static str {
        self.rules().name
    }

    /// The dialect of this build that `--help` spells `name`, or why there is none.
    pub fn named(name: &str) -> Result<Dialect, String> {
        let named = Dialect::built().into_iter().find(|dialect| dialect.name() == name);
        named.ok_or_else(|| format!("the dialect {name:?} is not one of this build's: {:?}", Dialect::built()))
    }

    /// The schema of a database given without one.
    pub fn default_schema(self) -> &'static str {
        self.rules().schema
    }
}

impl Serialize for Dialect {
    /// The dialect as its name.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl Grammar for Dialect {
    /// The dialect as polyglot-sql names it.
    fn polyglot(&self) -> DialectType {
        self.rules().polyglot
    }

    /// The rule by which the case of a name is normalized.
    fn strategy(&self) -> NormalizationStrategy {
        self.rules().case
    }

    /// The name that `text` spells, read alone as one identifier.
    fn name_spelled(&self, text: &str) -> Result<Name, String> {
        match self.relation_spelled(text, &[]).as_ref().map(RelationName::parts) {
            Ok([name]) => Ok(name.clone()),
            _ => Err(format!("{text:?} is not one identifier")),
        }
    }

    /// The name of `identifier`, parsed from `sql`, spelled as `sql` spells it, but a string
    /// read as a name in T-SQL, as `'x'` in `a as 'x'`, spelled as T-SQL quotes the string's
    /// text, `[x]`, as SQL Server names such a column by that text; none for an identifier
    /// that the parser made rather than read.
    fn name_of(&self, identifier: &Identifier, sql: &[char]) -> Option<Name> {
        let span = identifier.span?;
        let spelling: String = sql.get(span.start..span.end)?.iter().collect();
        if *self == Dialect::Tsql && spelling.starts_with('\'') {
            let named = Expression::Identifier(Identifier::quoted(identifier.name.clone()));
            return self.name_spelled(&self.generated(&named).ok()?).ok();
        }
        let normalized = self.normalized(identifier);
        Some(Name::of(spelling, identifier.name.clone(), normalized))
    }

    /// The name that `value`, a value of a pivot's `IN` parsed from `sql`, gives the pivot's
    /// column, `aggregate` its aggregate, as Snowflake names it: the value's alias, else a
    /// string's text, its quotes included, as `"'Q1'"` for `'Q1'`; and in T-SQL as SQL Server
    /// names it, by its identifier, as `[2020]`. None for an aggregate with an alias, which
    /// Snowflake adds to each value's text inside its quotes in a case that it does not state,
    /// for a string holding a single quote, whose name no document states, and for any other
    /// value.
    fn name_of_pivot_value(&self, value: &Expression, aggregate: &Expression, sql: &[char]) -> Option<Name> {
        if matches!(aggregate, Expression::Alias(_)) {
            return None;
        }
        match value {
            Expression::Column(column) if *self == Dialect::Tsql => self.name_of(&column.name, sql),
            Expression::PivotAlias(alias) => {
                let Expression::Column(column) = &alias.alias else { return None };
                self.name_of(&column.name, sql)
            }
            Expression::Literal(literal) => {
                let Literal::String(text) = literal.as_ref() else { return None };
                if text.contains("'") {
                    return None;
                }
                self.name_spelled(&format!("\"'{}'\"", text.replace("\"", "\"\""))).ok()
            }
            _ => None,
        }
    }

    /// The name that a pivot gives the column of `values`, one of each of its lists, and of `aggregate`, its
    /// only one where it is `alone`: as [`Grammar::name_of_pivot_value`] says in Snowflake and T-SQL;
    /// elsewhere the values' aliases or texts, joined by `_`, with what [`Dialect::alias_in_pivot`] says after.
    fn name_of_pivoted(
        &self,
        values: &[&Expression],
        aggregate: Option<&Expression>,
        alone: bool,
        sql: &[char],
    ) -> Option<Name> {
        if let Dialect::Snowflake | Dialect::Tsql = self {
            let [value] = values else { return None };
            return self.name_of_pivot_value(value, aggregate.filter(|_| alone)?, sql);
        }
        let after = self.alias_in_pivot(aggregate, alone)?.map(Some);
        let said = values.iter().map(|value| Dialect::text_of_pivoted(value)).chain(after);
        let text = said.collect::<Option<Vec<&str>>>()?.join("_");
        self.name_spelled(&text).or_else(|_| self.name_spelled(&format!("\"{}\"", text.replace('"', "\"\"")))).ok()
    }

    /// The name of the column at `at` of a list of `VALUES` that nothing names: `column1`, as Snowflake
    /// and PostgreSQL say; `col1`, as Databricks does; `col0`, as DuckDB does (run); none elsewhere.
    fn name_of_value(&self, at: usize) -> Option<Name> {
        let name = match self {
            Dialect::Snowflake | Dialect::Postgresql => format!("column{}", at + 1),
            Dialect::Databricks => format!("col{}", at + 1),
            Dialect::Duckdb => format!("col{at}"),
            Dialect::Tsql | Dialect::Redshift => return None,
        };
        self.name_spelled(&name).ok()
    }

    /// The relation that `text` names, a bare name read as the table of
    /// `SELECT * FROM <text>`, with no text outside its parts.
    fn relation_spelled(&self, text: &str, defaults: &[Name]) -> Result<RelationName, String> {
        let sql = format!("SELECT * FROM {text}");
        let refused = || format!("{text:?} is not a bare name");
        let Ok(Expression::Select(select)) = self.parse(&sql) else { return Err(refused()) };
        let Some(Expression::Table(table)) = select.from.as_ref().and_then(|from| from.expressions.first()) else {
            return Err(refused());
        };
        let chars: Vec<char> = sql.chars().collect();
        self.relation_of(table, &chars, defaults).filter(|relation| relation.to_string() == text).ok_or_else(refused)
    }

    /// The relation that `table`, parsed from `sql`, names, its missing schema then its
    /// missing database taken from `defaults`, the names that complete a name of one
    /// part, outermost first.
    fn relation_of(&self, table: &TableRef, sql: &[char], defaults: &[Name]) -> Option<RelationName> {
        let parts = [table.catalog.as_ref(), table.schema.as_ref(), Some(&table.name)].into_iter().flatten();
        let written: Vec<Name> = parts.map(|part| self.name_of(part, sql)).collect::<Option<_>>()?;
        let missing = defaults.len().saturating_sub(written.len() - 1);
        Some(RelationName::of(&defaults[..missing], written))
    }

    /// The defaults, the names that complete a name of one part, outermost first, after a `USE` of
    /// `kind` that names `parts`, each spelled as SQL text, `defaults` before it: a schema alone
    /// keeps the database; a database takes its schema, or the dialect's usual one. In Databricks,
    /// a `USE` of no kind or of a database is one of a schema, and one of a catalog is one of a
    /// database. None for a `USE` of anything else, such as a role, or of a name that does not
    /// read.
    fn after_use(&self, defaults: &[Name], kind: Option<UseKind>, parts: &[String]) -> Option<Vec<Name>> {
        let kind = match (&self, kind) {
            (Dialect::Databricks, None | Some(UseKind::Database)) => Some(UseKind::Schema),
            (Dialect::Databricks, Some(UseKind::Catalog)) => Some(UseKind::Database),
            (_, kind) => kind,
        };
        let name = |text: &str| self.name_spelled(text).ok();
        match (kind, parts) {
            (Some(UseKind::Schema), [schema]) => {
                let database = &defaults[..defaults.len().saturating_sub(1)];
                Some([database, &[name(schema)?]].concat())
            }
            (None | Some(UseKind::Database | UseKind::Schema), [database, schema @ ..]) if schema.len() < 2 => {
                let schema = schema.first().map_or(self.default_schema(), String::as_str);
                Some(vec![name(database)?, name(schema)?])
            }
            _ => None,
        }
    }

    /// Whether a `*` over `USING` or `NATURAL` lists the keys that the join merges first.
    fn keys_first(&self) -> bool {
        self.rules().keys_first
    }

    /// Whether an expression may read the alias of an item of its select list, where no column has that
    /// name: Snowflake's, DuckDB's, Redshift's and Databricks's may, as each documents a *lateral* alias;
    /// PostgreSQL's and T-SQL's may not.
    fn reads_aliases(&self) -> bool {
        !matches!(&self, Dialect::Postgresql | Dialect::Tsql)
    }

    /// Whether a `GROUP BY` may read the alias of an item of the select list, where no column has that name:
    /// each may, but T-SQL's.
    fn groups_by_aliases(&self) -> bool {
        *self != Dialect::Tsql
    }

    /// Whether a CTE may read itself without `RECURSIVE`: T-SQL has no such word, and in Snowflake it is
    /// optional.
    fn recursive_unmarked(&self) -> bool {
        matches!(&self, Dialect::Tsql | Dialect::Snowflake)
    }

    /// Whether a name in a `FROM` may walk into the value of a column of a source before it: Redshift's, of a
    /// `SUPER` value.
    fn navigates(&self) -> bool {
        *self == Dialect::Redshift
    }

    /// Whether `a[b:c]` takes a slice of an array, and `b:c` is no path into a value: in PostgreSQL. DuckDB
    /// slices too, and the parser knows it.
    fn slices(&self) -> bool {
        *self == Dialect::Postgresql
    }

    /// Whether `$2` is the second column of what a query reads, and no parameter: Snowflake's
    /// `[<alias>.]$<position>` (*SELECT*).
    fn counts_columns(&self) -> bool {
        *self == Dialect::Snowflake
    }

    /// Whether a script holds batches, which lines of `GO` separate, and statements that need no
    /// `;` between them, as T-SQL's does.
    fn batches(&self) -> bool {
        self.rules().batches
    }

    /// Whether the columns of a pivot and of an unpivot are told: Snowflake's, whose documentation
    /// says how it names and orders them.
    fn pivots(&self) -> bool {
        self.rules().pivots
    }

    /// Whether a pivot or an unpivot after a join reads the whole join: T-SQL's and Databricks's, whose
    /// grammars take a joined table there, and DuckDB's (run). Redshift's applies to no join, nor does
    /// Snowflake's `UNPIVOT`, and Snowflake's documentation does not say what its `PIVOT` reads there.
    fn pivots_joins(&self) -> bool {
        matches!(self, Dialect::Tsql | Dialect::Databricks | Dialect::Duckdb)
    }

    /// `MINUS`, where the dialect's documentation gives it as `EXCEPT`, else none: Snowflake's
    /// (*Set operators*), Redshift's (`r_UNION`) and Databricks's
    /// (`sql-ref-syntax-qry-select-setops`), each a synonym of `EXCEPT`; not DuckDB's,
    /// PostgreSQL's or T-SQL's, whose set operators are `UNION`, `INTERSECT` and `EXCEPT` alone.
    fn minus(&self) -> Option<&'static str> {
        matches!(&self, Dialect::Snowflake | Dialect::Redshift | Dialect::Databricks).then_some("MINUS")
    }
}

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

    /// The names that complete a name of one part, outermost first.
    pub fn read(&self, dialect: Dialect) -> Result<Vec<Name>, String> {
        if self.database.is_some() && self.schema.is_none() {
            return Err("the default database has no default schema".to_string());
        }
        [&self.database, &self.schema].into_iter().flatten().map(|text| dialect.name_spelled(text)).collect()
    }
}
