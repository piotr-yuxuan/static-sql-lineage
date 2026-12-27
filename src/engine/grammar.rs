// SPDX-License-Identifier: EUPL-1.2
//! What polyglot-sql is asked by the rules of the product that a text of SQL is written for.

use std::collections::HashMap;
use std::sync::LazyLock;

use polyglot_sql::ast_transforms::set_limit;
use polyglot_sql::expressions::{Expression, Identifier, Literal, Null, TableRef, UseKind};
use polyglot_sql::lineage::expand_cte_stars;
use polyglot_sql::optimizer::normalize_identifiers::{NormalizationStrategy, normalize_identifier};
use polyglot_sql::optimizer::{QualifyColumnsOptions, QualifyTablesOptions, qualify_columns, qualify_tables};
use polyglot_sql::parser::{Parser, ParserConfig};
use polyglot_sql::schema::MappingSchema;
use polyglot_sql::scope::{Scope, build_scope_for_dialect};
use polyglot_sql::traversal::transform_all;
use polyglot_sql::validation::{
    SchemaValidationOptions, ValidationSchema, mapping_schema_from_validation_schema_with_dialect, validate_with_schema,
};
use polyglot_sql::{
    AnalyzeQueryOptions, DialectType, Error, QueryAnalysis, Token, TokenType, ValidationError, analyze_query, generate,
    parse_one,
};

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

    /// The text that polyglot-sql reads for `sql`: `sql` lowered where the product's names
    /// ignore case, delimited or not; elsewhere, `sql` itself. The whole text is lowered, as
    /// polyglot-sql ignores the case of keywords, and no edge depends on a literal's.
    fn polyglot_text(&self, sql: &str) -> String {
        if self.strategy() == NormalizationStrategy::CaseInsensitive { sql.to_lowercase() } else { sql.to_string() }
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

    /// polyglot-sql's root scope of `query`.
    fn scope(&self, query: &Expression) -> Scope {
        build_scope_for_dialect(query, &HashMap::new(), Some(self.polyglot()))
    }

    /// The query that `text` holds, as [`held`] finds it.
    fn query(&self, text: &str) -> Result<Option<Expression>, Error> {
        self.parse(text).map(held)
    }

    /// What polyglot-sql's check of `text`, a query, against `schema`, that of its relations, says.
    fn checked(&self, text: &str, schema: &ValidationSchema) -> Vec<ValidationError> {
        let (text, options) = (self.polyglot_text(text), SchemaValidationOptions::default());
        validate_with_schema(&text, self.polyglot(), schema, &options).errors
    }

    /// polyglot-sql's analysis of `text`, a query, against `schema`, that of its relations.
    fn analyzed(&self, text: &str, schema: &ValidationSchema) -> Result<QueryAnalysis, Error> {
        let (text, dialect) = (self.polyglot_text(text), self.polyglot());
        let options = AnalyzeQueryOptions { dialect, schema: Some(schema.clone()), complexity_guard: None };
        analyze_query(&text, options)
    }

    /// `schema` in the form that polyglot-sql prepares a query and gives its lineage against.
    fn mapped(&self, schema: &ValidationSchema) -> MappingSchema {
        mapping_schema_from_validation_schema_with_dialect(schema, self.polyglot())
    }

    /// The scopes of `query` prepared against `schema` as the engine prepares a query for its
    /// lineage, its branches in parentheses read without them, which the engine would wrap in a
    /// derived table of its own; none where the preparation fails.
    fn prepared(&self, query: &Expression, schema: &MappingSchema) -> Option<Scope> {
        let polyglot = self.polyglot();
        // Unaliased tables kept, unaliased subqueries aliased, set operations kept.
        let tables = QualifyTablesOptions::new().with_alias_unaliased_tables(false);
        let tables = tables.with_normalize_set_operation_subqueries(false).with_dialect(polyglot);
        let columns = QualifyColumnsOptions::new().with_allow_partial(true).with_dialect(polyglot);
        let query = transform_all(query.clone(), &unwrapped).ok()?;
        let mut query = qualify_columns(qualify_tables(query, &tables), schema, &columns).ok()?;
        expand_cte_stars(&mut query, Some(schema));
        Some(self.scope(&query))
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

/// Whether the walk of our own answers, in the place of the engine's analysis: the switch that goes with the
/// old way.
pub static WALK: LazyLock<bool> = LazyLock::new(|| std::env::var_os("STATIC_SQL_LINEAGE_OLD_WAY").is_none());

/// The query that `statement` is, the outermost one where it is parenthesized: where the parentheses
/// alone keep some of its rows, under a limit whose count tells nothing, as `(select ...) limit 3`
/// means `select ... limit 3`, but where both order the rows: its own order then keeps none of them.
/// None for a statement that is not a query. For the walk, as it is written.
pub fn held(statement: Expression) -> Option<Expression> {
    let (ordered, limited) = tail(&statement);
    match statement {
        Expression::Subquery(held) if held.alias.is_none() && !*WALK => {
            let (own_order, own_limit) = tail(&held.this);
            let kept = limited && !own_limit && !(ordered && own_order);
            Some(if kept { set_limit(held.this, 1) } else { held.this })
        }
        query @ (Expression::Select(_)
        | Expression::Union(_)
        | Expression::Intersect(_)
        | Expression::Except(_)
        | Expression::Subquery(_)) => Some(query),
        _ => None,
    }
}

/// Whether `query`, or the parentheses that it is, has an `ORDER BY` of its own; and whether it keeps
/// some of its rows alone, by its own limit, offset, `FETCH` or `TOP`.
pub fn tail(query: &Expression) -> (bool, bool) {
    let (order, limit, offset, other) = match query {
        Expression::Select(select) => {
            let other = select.fetch.is_some() || select.top.is_some();
            (&select.order_by, select.limit.is_some(), select.offset.is_some(), other)
        }
        Expression::Union(set) => (&set.order_by, set.limit.is_some(), set.offset.is_some(), false),
        Expression::Intersect(set) => (&set.order_by, set.limit.is_some(), set.offset.is_some(), false),
        Expression::Except(set) => (&set.order_by, set.limit.is_some(), set.offset.is_some(), false),
        Expression::Subquery(held) => (&held.order_by, held.limit.is_some(), held.offset.is_some(), false),
        _ => return (false, false),
    };
    (order.is_some(), limit || offset || other)
}

/// The two branches of `node`, where it is a set operation.
pub fn branches(node: &mut Expression) -> Option<[&mut Expression; 2]> {
    match node {
        Expression::Union(set) => Some([&mut set.left, &mut set.right]),
        Expression::Intersect(set) => Some([&mut set.left, &mut set.right]),
        Expression::Except(set) => Some([&mut set.left, &mut set.right]),
        _ => None,
    }
}

/// `node`, where it is a set operation, with each of its branches that stands in parentheses
/// without them.
pub fn unwrapped(mut node: Expression) -> polyglot_sql::Result<Expression> {
    for branch in branches(&mut node).into_iter().flatten() {
        if let Expression::Subquery(subquery) = branch
            && subquery.alias.is_none()
        {
            *branch = std::mem::replace(&mut subquery.this, Expression::Null(Null));
        }
    }
    Ok(node)
}
