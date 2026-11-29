// SPDX-License-Identifier: EUPL-1.2
//! The workarounds written since R26 for polyglot-sql's faults: a function each, naming
//! its faults, their issues if any and their rows of `tests/engine.rs`, whose reasons name
//! it back. Each changes nothing where its faults do not occur and keeps every place; where
//! it cannot be exact, the answer keeps a gap, or the engine's refusal.

use polyglot_sql::expressions::{Alias, Expression, Function};
use polyglot_sql::scope::{Scope, build_scope};
use polyglot_sql::traversal::{ExpressionWalk, transform_all};
use polyglot_sql::{QueryAnalysis, Token, TokenType};

use crate::answer::{Gap, GapReason, star_alone};
use crate::dialect::Dialect;
use crate::relation::Name;
use crate::script::{blank, nestings, upper_words};
use crate::write::{Piece, Sql, holds_merged_star, named, scopes, star_listed};

/// The words that a parenthesised branch of a set operation holds none of outside its own
/// parentheses, for it to mean the same without them: a set operation's, the first four,
/// then those of a query's own order, limit and CTEs.
const HELD: [&str; 10] = ["UNION", "INTERSECT", "EXCEPT", "MINUS", "ORDER", "LIMIT", "OFFSET", "FETCH", "TOP", "WITH"];

/// Every comment of `chars`, whose tokens are `tokens`, as spaces by [`blank`]: the
/// characters between tokens and after the last, a text of no token left as it is, and
/// each `Hint` token, which polyglot-sql makes of every `/*+ ... */`. No comment bears on
/// lineage, and two faults go, in every dialect: a `/*+ ... */` in an expression or after
/// a column refused, "Unexpected token: Hint" (row `hint_in_an_expression`); a qualified
/// `*` on a line after a comment analysed as one projection `*`, which names no column
/// (row `qualified_star_after_a_comment`).
pub fn uncommented(chars: &mut [char], tokens: &[Token]) {
    let mut from = 0;
    for token in tokens {
        let hint = token.token_type == TokenType::Hint;
        blank(chars, from..if hint { token.span.end } else { token.span.start });
        from = token.span.end;
    }
    blank(chars, from..if tokens.is_empty() { 0 } else { chars.len() });
}

/// A `CREATE VIEW` whose query's first branch of a set operation is in parentheses, right
/// after the view's `AS` or after a `(` that follows it, as dbt writes
/// `create view v as ( (select ...) union all (select ...) )`, which polyglot-sql refuses
/// in every dialect, taking that branch for the view's whole query (row
/// `parenthesised_first_branch`): `chars`, whose tokens are `tokens`, with that branch's `(`
/// and `)` as spaces, where a set operation's word follows its `)` and it holds none of
/// [`HELD`] outside its own parentheses; else as it is, and the view stays refused.
pub fn unparenthesised(chars: &mut [char], tokens: &[Token]) {
    let depths = nestings(tokens);
    let upper = upper_words(tokens);
    let words: Vec<&str> = upper.iter().map(String::as_str).collect();
    let Some(r#as) = words.iter().zip(&depths).position(|pair| pair == (&"AS", &0)) else { return };
    let open = r#as + 1 + usize::from(words[r#as + 1..].starts_with(&["(", "("]));
    let view = words[0] == "CREATE" && words[..r#as].contains(&"VIEW");
    let branch = view && words[open..].starts_with(&["(", "SELECT"]);
    let Some(close) = (open + 1..tokens.len()).find(|&at| depths[at] == depths[open]) else { return };
    let held = (open + 1..close).any(|at| depths[at] == depths[open] + 1 && HELD.contains(&words[at]));
    if branch && !held && HELD[..4].contains(words.get(close + 1).unwrap_or(&"")) {
        blank(chars, tokens[open].span.start..tokens[open].span.end);
        blank(chars, tokens[close].span.start..tokens[close].span.end);
    }
}

/// In Snowflake, `COPY GRANTS` after `CLUSTER BY (...)`, and `WITH TAG (...)`, which
/// polyglot-sql refuses in a `CREATE` (row `snowflake_grants_and_tags`): `chars`, whose
/// tokens are `tokens`, with each before the statement's first `AS` outside parentheses as
/// spaces, a tag's list with it; neither bears on lineage. A CTE named `tag` after that
/// `AS`, and every other dialect's text, are left as they are.
pub fn without_grants_and_tags(chars: &mut [char], tokens: &[Token], dialect: Dialect) {
    let depths = nestings(tokens);
    let upper = upper_words(tokens);
    let words: Vec<&str> = upper.iter().map(String::as_str).collect();
    if dialect != Dialect::Snowflake || words.first() != Some(&"CREATE") {
        return;
    }
    let head = words.iter().zip(&depths).position(|pair| pair == (&"AS", &0)).unwrap_or(words.len());
    for at in 0..head {
        let end = match &words[at..] {
            ["COPY", "GRANTS", ..] if words[..at].contains(&"CLUSTER") => Some(at + 1),
            ["WITH", "TAG", "(", ..] => (at + 3..tokens.len()).find(|&end| depths[end] == depths[at + 2]),
            _ => None,
        };
        let Some(end) = end else { continue };
        blank(chars, tokens[at].span.start..tokens[end].span.end);
    }
}

/// T-SQL's alias written before its expression, `<name> = <expression>` in a select list,
/// which polyglot-sql reads as a comparison (tobilg/polyglot#577, row `polyglot_577`):
/// `tree`, a piece's, or else `statement`, with each such item as `<expression> AS <name>`,
/// `<name>` a column of one part and no variable, which `@` opens; `tree` itself where no
/// item is one. A piece so rewritten is read from its generated text, as a view's is.
pub fn equals_aliased(tree: Option<Expression>, statement: &Expression, dialect: Dialect) -> Option<Expression> {
    if dialect != Dialect::Tsql {
        return tree;
    }
    let named = |item: Expression| {
        let Expression::Eq(comparison) = &item else { return item };
        let Expression::Column(column) = &comparison.left else { return item };
        if column.table.is_some() || column.name.name.starts_with('@') {
            return item;
        }
        Expression::Alias(Box::new(Alias::new(comparison.right.clone(), column.name.clone())))
    };
    let original = tree.clone().unwrap_or_else(|| statement.clone());
    let rewritten = transform_all(original.clone(), &|expression| match expression {
        Expression::Select(mut select) => {
            select.expressions = select.expressions.into_iter().map(named).collect();
            Ok(Expression::Select(select))
        }
        expression => Ok(expression),
    });
    rewritten.ok().filter(|rewritten| *rewritten != original).or(tree)
}

/// Each table of one part in `query`, read from `sql`, that the dialect keeps apart from a
/// CTE of the query but whose name's text is the CTE's, as `"c"` beside `with c as (...)`
/// in Snowflake, which polyglot-sql takes for the CTE, its names compared ignoring ASCII
/// case alone (tobilg/polyglot#576, row `polyglot_576`): a gap, `ambiguous_relation`, so
/// that the write is not traced. [`Name::apart_by_case`] ignores more than ASCII case: at
/// most more gaps.
pub fn taken_for_ctes(query: &Expression, sql: &Sql) -> Vec<Gap> {
    let root = build_scope(query);
    let mut gaps = Vec::new();
    for (_, scope, _) in scopes(&root, &[], sql.dialect) {
        let Expression::Cte(cte) = &scope.expression else { continue };
        for item in query.dfs() {
            let Expression::Table(table) = item else { continue };
            let (name, alias) =
                (Name::of(&table.name, &sql.chars, sql.dialect), Name::of(&cte.alias, &sql.chars, sql.dialect));
            let taken = name.zip(alias).is_some_and(|(name, alias)| name.apart_by_case(&alias));
            if table.schema.is_none() && table.catalog.is_none() && taken {
                let detail = format!("{} and the CTE {}", table.name.name, cte.alias.name);
                gaps.push(Gap::of(GapReason::AmbiguousRelation, None, detail));
            }
        }
    }
    gaps
}

/// A `*` over a join that merges keys, which polyglot-sql expands with each key at its
/// first place in every dialect, where Snowflake, PostgreSQL, Redshift and Databricks list
/// the keys first (row `star_order_over_using`): `order`, but none for `piece` mapped by
/// position, a contribute write's or a column list's, where its query's own outputs, as
/// `sql` names them, keys first by the dialect, are not the projections of `analysis` in
/// their order by [`Name::reported_as`], an output that the query does not name compared
/// with none.
pub fn unswapped(
    order: Option<Vec<usize>>,
    piece: &Piece,
    sql: &Sql,
    query: &Expression,
    analysis: &QueryAnalysis,
) -> Option<Vec<usize>> {
    if piece.columns.is_none() {
        return order;
    }
    let names = named(query, &[], sql).unwrap_or_default();
    let projections = &analysis.projections;
    let alike = names.iter().zip(projections).all(|(name, projection)| {
        name.as_ref().is_none_or(|name| projection.name.as_deref().is_some_and(|text| name.reported_as(text)))
    });
    order.filter(|_| alike && names.len() == projections.len())
}

/// The same `*` read through a derived table's column list, which polyglot-sql maps by
/// position in its own order, through every level, where the dialect lists the keys first
/// (row `star_order_over_using`): `order`, but none in such a dialect where a derived
/// table's column list renames a `*`, in any branch or level of its query, and a `SELECT` of
/// `query` holds a `*` over a join that merges keys, since the projections do not show what
/// the list renames.
pub fn unswapped_by_derived_tables(
    order: Option<Vec<usize>>,
    query: &Expression,
    dialect: Dialect,
) -> Option<Vec<usize>> {
    let merging = holds_merged_star(query);
    let renamed = query.dfs().any(|item| {
        let Expression::Subquery(subquery) = item else { return false };
        !subquery.column_aliases.is_empty() && subquery.this.dfs().filter_map(Expression::as_select).any(star_listed)
    });
    order.filter(|_| !dialect.keys_first() || !merging || !renamed)
}

/// A CTE's column list over a `*`, which polyglot-sql reads against the `*` unexpanded, in
/// every dialect, giving the list's first column no value and the others nothing (row
/// `cte_column_list_over_a_star`); and, where the dialect lists the keys first and `query`
/// holds a `*` over merged keys, one over any `SELECT` of a `*`, as a set operation's
/// branches, which polyglot-sql maps in its own order (row `star_order_over_using`):
/// `order`, but none where such a list renames such a `*` at any level of `query`, in the
/// `WITH` of a set operation too.
pub fn order_without_cte_lists(order: Option<Vec<usize>>, query: &Expression, dialect: Dialect) -> Option<Vec<usize>> {
    let root = build_scope(query);
    let keyed = dialect.keys_first() && holds_merged_star(query);
    let renamed = |(_, scope, _): &(String, &Scope, Option<Name>)| {
        let Expression::Cte(cte) = &scope.expression else { return false };
        let mut selects = cte.this.dfs().filter_map(Expression::as_select);
        let starred = cte.this.as_select().is_some_and(star_listed) || keyed && selects.any(star_listed);
        !cte.columns.is_empty() && starred
    };
    order.filter(|_| !scopes(&root, &[], dialect).iter().any(renamed))
}

/// The functions of `*` alone in the select lists of the CTEs of `query`'s `WITH` that
/// polyglot-sql traces, as Snowflake's `hash(*)` (row `snowflake_star_argument_in_a_cte`),
/// where it traces no other function of `*` (row `star_argument_other_functions`): each
/// whose name is on the path of an upstream reference of `analysis` and occurs once in
/// `text`, the query's, so that no other use of the name could have put it there.
pub fn traced_in_ctes(query: &Expression, analysis: &QueryAnalysis, text: &str) -> usize {
    let Some(with) = query.as_select().and_then(|select| select.with.as_ref()) else { return 0 };
    let references = analysis.projections.iter().flat_map(|projection| &projection.upstream);
    let traced: Vec<String> =
        references.flat_map(|reference| &reference.path_functions).map(|name| name.to_lowercase()).collect();
    let text = text.to_lowercase();
    let once = |function: &&Function| {
        let name = function.name.to_lowercase();
        text.matches(&name).count() == 1 && traced.contains(&name)
    };
    let items = with.ctes.iter().filter_map(|cte| cte.this.as_select()).flat_map(|select| &select.expressions);
    items.filter_map(star_alone).filter(once).count()
}
