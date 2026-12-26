// SPDX-License-Identifier: EUPL-1.2
//! What polyglot-sql is asked by the rules of the product that a text of SQL is written for.

use std::collections::HashMap;

use polyglot_sql::ast_transforms::set_limit;
use polyglot_sql::expressions::{Expression, Identifier, Null, TableRef, UseKind};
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

    /// The relation that `text` names, a bare name completed by `defaults`.
    fn relation_spelled(&self, text: &str, defaults: &[Name]) -> Result<RelationName, String>;

    /// The relation that `table`, parsed from `sql`, names, completed by `defaults`.
    fn relation_of(&self, table: &TableRef, sql: &[char], defaults: &[Name]) -> Option<RelationName>;

    /// The defaults after a `USE` of `kind` that names `parts`, `defaults` before it.
    fn after_use(&self, defaults: &[Name], kind: Option<UseKind>, parts: &[String]) -> Option<Vec<Name>>;

    /// Whether a `*` over `USING` or `NATURAL` lists the keys that the join merges first.
    fn keys_first(&self) -> bool;

    /// Whether a script holds batches, and statements that need no `;` between them.
    fn batches(&self) -> bool;

    /// Whether the columns of a pivot and of an unpivot are told.
    fn pivots(&self) -> bool;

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
        tracing::trace_span!("parse_one").in_scope(|| self.parse(text)).map(held)
    }

    /// What polyglot-sql's check of `text`, a query, against `schema`, that of its relations, says.
    fn checked(&self, text: &str, schema: &ValidationSchema) -> Vec<ValidationError> {
        let (text, options) = (self.polyglot_text(text), SchemaValidationOptions::default());
        let checked = tracing::trace_span!("validate_with_schema")
            .in_scope(|| validate_with_schema(&text, self.polyglot(), schema, &options));
        checked.errors
    }

    /// polyglot-sql's analysis of `text`, a query, against `schema`, that of its relations.
    fn analyzed(&self, text: &str, schema: &ValidationSchema) -> Result<QueryAnalysis, Error> {
        let (text, dialect) = (self.polyglot_text(text), self.polyglot());
        let options = AnalyzeQueryOptions { dialect, schema: Some(schema.clone()), complexity_guard: None };
        tracing::trace_span!("analyze_query").in_scope(|| analyze_query(&text, options))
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
        let query = tracing::trace_span!("qualify_tables").in_scope(|| qualify_tables(query, &tables));
        let mut query =
            tracing::trace_span!("qualify_columns").in_scope(|| qualify_columns(query, schema, &columns)).ok()?;
        tracing::trace_span!("expand_cte_stars").in_scope(|| expand_cte_stars(&mut query, Some(schema)));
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

/// The query that `statement` is, the outermost one where it is parenthesized: where the parentheses
/// alone keep some of its rows, under a limit whose count tells nothing, as `(select ...) limit 3`
/// means `select ... limit 3`, but where both order the rows: its own order then keeps none of them.
/// None for a statement that is not a query.
pub fn held(statement: Expression) -> Option<Expression> {
    let (ordered, limited) = tail(&statement);
    match statement {
        Expression::Subquery(held) if held.alias.is_none() => {
            let (own_order, own_limit) = tail(&held.this);
            let kept = limited && !own_limit && !(ordered && own_order);
            Some(if kept { set_limit(held.this, 1) } else { held.this })
        }
        query @ (Expression::Select(_) | Expression::Union(_) | Expression::Intersect(_) | Expression::Except(_)) => {
            Some(query)
        }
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
