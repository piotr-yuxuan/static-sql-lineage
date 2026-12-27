// SPDX-License-Identifier: EUPL-1.2
//! The dialects of this build.

use polyglot_sql::DialectType;
use polyglot_sql::expressions::{Expression, Identifier, Literal, TableRef, UseKind};
use serde::{Deserialize, Serialize, Serializer};

use crate::engine::grammar::{Grammar, literal, parts_of};
use crate::engine::workaround;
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

/// The rule for the case of names: an unquoted one is lowered or raised, and a quoted one is exact; or it is
/// ignored, of each.
#[derive(Clone, Copy)]
enum Case {
    Lowered,
    Raised,
    Ignored,
}

/// What sets a dialect apart: its name, as `--help` spells it; polyglot-sql's name for
/// it; its rule for the case of names, quoted or not; the schema of a database given without one;
/// whether a `*` over `USING` or `NATURAL` lists the keys that the join merges first; whether a
/// script holds batches; and whether the columns of a pivot are told.
struct Rules {
    name: &'static str,
    polyglot: DialectType,
    case: Case,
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

    /// The form of the name of `identifier` under the rule for case, by which names are compared.
    pub fn normalized(&self, identifier: &Identifier) -> String {
        match (self.rules().case, identifier.quoted) {
            (Case::Lowered | Case::Raised, true) => identifier.name.clone(),
            (Case::Raised, false) => identifier.name.to_uppercase(),
            (Case::Lowered, false) | (Case::Ignored, _) => identifier.name.to_lowercase(),
        }
    }

    /// The name that `value`, a value of a pivot's `IN` parsed from `sql`, gives the pivot's
    /// column, `aggregate` its aggregate, as Snowflake names it: the value's alias, else a
    /// string's text, its quotes included, as `"'Q1'"` for `'Q1'`; and in T-SQL as SQL Server
    /// names it, by its identifier, as `[2020]`. None for an aggregate with an alias, which
    /// Snowflake adds to each value's text inside its quotes in a case that it does not state,
    /// for a string holding a single quote, whose name no document states, and for any other
    /// value.
    pub fn name_of_pivot_value(&self, value: &Expression, aggregate: &Expression, sql: &[char]) -> Option<Name> {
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
                self.name_quoted(&format!("'{text}'"))
            }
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
    /// states.
    fn rules(self) -> Rules {
        // Name, polyglot-sql's name, case, default schema, keys first.
        let rules = |name, polyglot, case, schema, keys_first| {
            let (batches, pivots) = (false, false);
            Rules { name, polyglot, case, schema, keys_first, batches, pivots }
        };
        match self {
            Dialect::Snowflake => {
                Rules { pivots: true, ..rules("snowflake", DialectType::Snowflake, Case::Raised, "PUBLIC", true) }
            }
            Dialect::Tsql => Rules { batches: true, ..rules("tsql", DialectType::TSQL, Case::Ignored, "dbo", false) },
            Dialect::Duckdb => rules("duckdb", DialectType::DuckDB, Case::Ignored, "main", false),
            Dialect::Postgresql => rules("postgresql", DialectType::PostgreSQL, Case::Lowered, "public", true),
            // Redshift's documentation says nothing of the order of a `*` over `USING`: the
            // SQL standard's, for a joined table, puts the merged keys first, as PostgreSQL does.
            Dialect::Redshift => rules("redshift", DialectType::Redshift, Case::Ignored, "public", true),
            Dialect::Databricks => rules("databricks", DialectType::Databricks, Case::Ignored, "default", true),
        }
    }

    /// The dialect's name, as `--help` spells it.
    pub fn name(self) -> &'static str {
        self.rules().name
    }

    /// The dialect of this build that `--help` spells `name`, or why there is none.
    pub fn named(name: &str) -> Result<Dialect, String> {
        let named = Dialect::built().into_iter().find(|dialect| dialect.name() == name);
        let names = || Vec::from_iter(Dialect::built().into_iter().map(Dialect::name)).join(", ");
        named.ok_or_else(|| format!("the dialect {name:?} is not one of this build's: {}", names()))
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
            return self.name_quoted(&identifier.name);
        }
        let identifier = workaround::written(identifier, &spelling);
        let normalized = self.normalized(&identifier);
        Some(Name::of(spelling, identifier.name, normalized))
    }

    /// The name that a pivot gives the column of `values`, one of each of its lists, and of `aggregate`, its
    /// only one where it is `alone`: as [`Dialect::name_of_pivot_value`] says in Snowflake and T-SQL;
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
        self.name_said(&text)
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
        let written: Vec<Name> = parts_of(table).map(|part| self.name_of(part, sql)).collect::<Option<_>>()?;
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

    /// Whether a CTE may read one that is after it, under `RECURSIVE`: PostgreSQL's (*SELECT*, *WITH Clause*).
    fn reads_later_ctes(&self) -> bool {
        *self == Dialect::Postgresql
    }

    /// Whether `word`, unquoted, means something of the language even where a column has this name: the words of
    /// the standard for the time and for who runs the query that the product reserves, as Snowflake's *Reserved &
    /// limited keywords*, Redshift's *Reserved words*, T-SQL's *Reserved keywords* and PostgreSQL's *SQL Key
    /// Words* list them. DuckDB (run) and Databricks (*Name resolution*) read the column.
    fn reserves(&self, word: &str) -> bool {
        const NOW: [&str; 4] = ["current_date", "current_time", "current_timestamp", "current_user"];
        const LOCAL: [&str; 2] = ["localtime", "localtimestamp"];
        const USERS: [&str; 2] = ["session_user", "user"];
        const OWN: [&str; 4] = ["system_user", "current_role", "current_catalog", "current_schema"];
        let words: &[&[&str]] = match self {
            Dialect::Duckdb | Dialect::Databricks => &[],
            Dialect::Snowflake => &[&NOW, &LOCAL],
            Dialect::Redshift => &[&NOW, &LOCAL, &USERS],
            Dialect::Tsql => &[&NOW, &USERS, &OWN[..1]],
            Dialect::Postgresql => &[&NOW, &LOCAL, &USERS, &OWN],
        };
        words.iter().copied().flatten().any(|reserved| word.eq_ignore_ascii_case(reserved))
    }

    /// Whether `ARRAY[...]` makes an array, and is no element of a column of this name: where the word is
    /// reserved, or as DuckDB does (run).
    fn makes_arrays(&self) -> bool {
        !matches!(self, Dialect::Snowflake | Dialect::Databricks)
    }

    /// Whether `x -> y` in the arguments of a function is a function of `x`, and no path into its value: but in
    /// PostgreSQL (*JSON Functions and Operators*), whose grammar Redshift has; the parser tells DuckDB's apart.
    fn takes_lambdas(&self) -> bool {
        !matches!(self, Dialect::Postgresql | Dialect::Redshift)
    }

    /// Whether `function`, in a select list, gives a row for each element of what it reads: DuckDB's `UNNEST`
    /// (*Unnesting*), PostgreSQL's *Set Returning Functions*, with those of its JSON values and of its strings,
    /// and Databricks's *Table-valued generator functions*.
    fn repeats_rows(&self, function: &str) -> bool {
        let named: &[&str] = match self {
            Dialect::Duckdb => &["unnest"],
            Dialect::Postgresql => &[
                "unnest",
                "generate_series",
                "generate_subscripts",
                "json_array_elements",
                "json_array_elements_text",
                "jsonb_array_elements",
                "jsonb_array_elements_text",
                "json_each",
                "json_each_text",
                "jsonb_each",
                "jsonb_each_text",
                "json_object_keys",
                "jsonb_object_keys",
                "json_populate_recordset",
                "jsonb_populate_recordset",
                "jsonb_path_query",
                "jsonb_path_query_tz",
                "regexp_matches",
                "regexp_split_to_table",
                "string_to_table",
            ],
            Dialect::Databricks => {
                &["explode", "explode_outer", "posexplode", "posexplode_outer", "inline", "inline_outer", "stack"]
            }
            Dialect::Snowflake | Dialect::Redshift | Dialect::Tsql => &[],
        };
        named.iter().any(|named| function.eq_ignore_ascii_case(named))
    }

    /// Those that repeat rows in a select list, with Snowflake's `FLATTEN`, `GENERATOR`, `SPLIT_TO_TABLE` and
    /// `STRTOK_SPLIT_TO_TABLE` (*Table functions*), Databricks's `json_tuple`, `parse_url_tuple` and
    /// `variant_explode` (*Table-valued functions*), and Redshift's `UNNEST` (*FROM clause*).
    fn computes_rows(&self, function: &str) -> bool {
        let named: &[&str] = match self {
            Dialect::Snowflake => &["flatten", "generator", "split_to_table", "strtok_split_to_table"],
            Dialect::Databricks => &["json_tuple", "parse_url_tuple", "variant_explode", "variant_explode_outer"],
            Dialect::Redshift => &["unnest"],
            Dialect::Duckdb | Dialect::Postgresql | Dialect::Tsql => &[],
        };
        let function = function.trim();
        self.repeats_rows(function) || named.iter().any(|named| function.eq_ignore_ascii_case(named))
    }

    /// Whether `function`, of `count` arguments, an item of a select list, gives several columns, or may, `named` by
    /// one alias or not: DuckDB's `UNNEST` (run), of the fields of a struct, whose names are their own, or, with an
    /// argument more, of what is nested; and Databricks's *Table-valued generator functions*, `EXPLODE` for the two
    /// of a map, which take an alias for each column.
    fn gives_several(&self, function: &str, count: usize, named: bool) -> bool {
        let several: &[&str] = match self {
            Dialect::Duckdb if !named || count > 1 => &["unnest"],
            Dialect::Databricks if !named => &[
                "explode",
                "explode_outer",
                "inline",
                "inline_outer",
                "json_tuple",
                "parse_url_tuple",
                "posexplode",
                "posexplode_outer",
                "stack",
            ],
            _ => &[],
        };
        several.iter().any(|several| function.eq_ignore_ascii_case(several))
    }

    /// Whether `COLUMNS(...)` stands for the columns that its argument chooses: DuckDB's (*Star Expression*).
    fn chooses_columns(&self) -> bool {
        *self == Dialect::Duckdb
    }

    /// Whether `IDENTIFIER('...')` is what the text in it names: Databricks's (*IDENTIFIER
    /// clause*) and Snowflake's, whose page (*Literals and variables as identifiers*) shows it for relations and
    /// functions, and says nothing of a column.
    fn names_by_text(&self) -> bool {
        matches!(self, Dialect::Snowflake | Dialect::Databricks)
    }

    /// Whether `$name` is a column that the definition of a table alone tells: T-SQL's `$IDENTITY` and
    /// `$ROWGUID` (*SELECT Clause*), whose variables begin by `@`.
    fn told_by_table(&self, name: &str) -> bool {
        *self == Dialect::Tsql && ["identity", "rowguid"].iter().any(|told| name.eq_ignore_ascii_case(told))
    }

    /// Whether the first of the `count` arguments of `function` is a word: a part of a date in Databricks, whose
    /// functions of two arguments take none, and in T-SQL's `DATE_BUCKET`; a type in T-SQL's `IDENTITY` and in
    /// Redshift's `CONVERT`. The parser knows the others.
    fn opens_by_word(&self, function: &str, count: usize) -> bool {
        let named: &[&str] = match self {
            Dialect::Databricks if count == 3 => {
                &["dateadd", "date_add", "datediff", "date_diff", "timestampadd", "timestampdiff"]
            }
            Dialect::Tsql => &["date_bucket", "identity"],
            Dialect::Redshift => &["convert"],
            _ => &[],
        };
        named.iter().any(|named| function.eq_ignore_ascii_case(named))
    }

    /// Whether `name`, after that of a sequence, is a number of it: Snowflake's `NEXTVAL` (*Using Sequences*).
    fn is_of_sequence(&self, name: &str) -> bool {
        *self == Dialect::Snowflake && name.eq_ignore_ascii_case("nextval")
    }

    /// Whether `@ a` is the absolute value of `a`, which the parser reads as a variable: Redshift's
    /// (*Mathematical operator symbols*); it knows PostgreSQL's and DuckDB's.
    fn takes_absolute(&self) -> bool {
        *self == Dialect::Redshift
    }

    /// Whether a derived table may read what stands before it without the word `LATERAL`: in DuckDB (*FROM and
    /// JOIN Clauses*).
    fn lateral_unmarked(&self) -> bool {
        *self == Dialect::Duckdb
    }

    /// Whether a script holds batches, which lines of `GO` separate, and statements that need no
    /// `;` between them, as T-SQL's does.
    fn batches(&self) -> bool {
        self.rules().batches
    }

    /// Whether the product's documentation says in which order the columns of a pivot and of an unpivot come:
    /// Snowflake's does, and how it names them.
    fn tells_pivot_order(&self) -> bool {
        self.rules().pivots
    }

    /// Whether a pivot or an unpivot after a join reads the whole join: T-SQL's and Databricks's, whose
    /// grammars take a joined table there, and DuckDB's (run). Redshift's applies to no join, nor does
    /// Snowflake's `UNPIVOT`, and Snowflake's documentation does not say what its `PIVOT` reads there.
    fn pivots_joins(&self) -> bool {
        matches!(self, Dialect::Tsql | Dialect::Databricks | Dialect::Duckdb)
    }

    /// DuckDB's, run: `select * from (select * from s join u on s.k = u.k) d` gives `k` and `k_1`, but
    /// `select * replace (1 as k)` in it gives one `k`. Elsewhere, a reference to either is ambiguous.
    fn numbers_names(&self) -> bool {
        *self == Dialect::Duckdb
    }

    /// DuckDB's, run: `select k from s join u using (k) join w on true` gives the key of `s` and `u`. Elsewhere, `k`
    /// may be the column of `w` too, and is ambiguous.
    fn prefers_merged_keys(&self) -> bool {
        *self == Dialect::Duckdb
    }

    /// T-SQL's `UPDATE`, `DELETE`, `INSERT` and `MERGE`, whose target may be a CTE or a derived table that stands for
    /// the one table whose columns it takes (*UPDATE*, on *common table expressions*).
    fn writes_through_queries(&self) -> bool {
        *self == Dialect::Tsql
    }

    /// The names by which what a statement gives back calls the rows of its target: those of T-SQL's `OUTPUT`,
    /// which takes the target's own name for none of them.
    fn returned_aliases(&self) -> &'static [&'static str] {
        if *self == Dialect::Tsql { &["inserted", "deleted"] } else { &[] }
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
