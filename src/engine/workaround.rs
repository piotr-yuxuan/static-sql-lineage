// SPDX-License-Identifier: EUPL-1.2
//! Every workaround of polyglot-sql's faults (R26), a function each, naming its faults,
//! their issues if any and their rows of `tests/engine.rs`, whose reasons name it back; no
//! other module holds one. Each changes nothing where its faults do not occur and keeps every
//! place; where it cannot be exact, the answer keeps a gap, or the engine's refusal.

use std::collections::HashSet;
use std::ops::Range;

use polyglot_sql::expressions::{
    Alias, Expression, Function, Identifier, Join, Literal, NamedWindow, Over, Select, Subquery, TableRef, ViewColumn,
};
use polyglot_sql::schema::MappingSchema;
use polyglot_sql::scope::SourceKind;
use polyglot_sql::traversal::{ExpressionWalk, is_set_operation, transform_all};
use polyglot_sql::{
    ColumnUseContext, DialectType, LineageNode, ProjectionFact, QueryAnalysis, ReferenceConfidence, SetOperator, Token,
    TokenType, ValidationError, lineage_at_with_schema,
};

use crate::answer::{Gap, GapReason, Holder, Key, Kind, filters};
use crate::engine::grammar::{Grammar, branches, held};
use crate::engine::naming::{
    added_columns, ctes_in_scope, known_by, merges_keys, name, named, natural, projected_as, query_of, relations_of,
    source_columns, sources, tables_of_one_part, windows_named,
};
use crate::engine::scoped::{ScopeKind, ScopePath, Scoped, alias_of, in_scope};
use crate::engine::sql::Sql;
use crate::engine::words::{COMPARED, SETS, Words, covered, first_at};
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};

/// The words that a parenthesized branch of a set operation holds none of outside its own
/// parentheses, for it to mean the same without them: a set operation's, the first four, as
/// [`SETS`] gives them, then those of a query's own order and limit.
const HELD: [&str; 9] = [SETS[0], SETS[1], SETS[2], SETS[3], "ORDER", "LIMIT", "OFFSET", "FETCH", "TOP"];

/// Every comment of `chars`, whose tokens are `tokens`, as spaces by [`blank`]: the
/// characters between tokens and after the last, a text of no token left as it is, and
/// each `Hint` token, which polyglot-sql makes of every `/*+ ... */`. No comment bears on
/// lineage, and two faults go, in every dialect: a `/*+ ... */` in an expression or after
/// a column refused, "Unexpected token: Hint" (row `hint_in_an_expression`); a qualified
/// `*` on a line after a comment analyzed as one projection `*`, which names no column
/// (row `qualified_star_after_a_comment`). The functions that read select lists, those of
/// `src/engine/naming.rs`, `Routes::reads`, `Kind::expressed`, `listed_reads`, `listed_holders`,
/// `star_listed`, `wildcard_arguments`, `traced_in_ctes` and `strings_aliased`, rest on this
/// function too: polyglot-sql wraps an item after a comment, a `*` among them, in an `Annotated`,
/// which those functions do not unwrap, since every text whose answer they give is blanked of
/// comments first.
/// Removing this function once a version of polyglot-sql passes both rows means having those
/// functions unwrap the `Annotated` again.
pub fn uncommented(chars: &mut [char], tokens: &[Token]) {
    let mut from = 0;
    for token in tokens {
        let hint = token.token_type == TokenType::Hint;
        blank(chars, from..if hint { token.span.end } else { token.span.start });
        from = token.span.end;
    }
    blank(chars, from..if tokens.is_empty() { 0 } else { chars.len() });
}

/// The characters of `text`, a statement, as polyglot-sql is given them under `dialect`, without what
/// [`uncommented`], [`unparenthesized`] and [`without_grants_and_tags`] read as spaces, and their
/// words, those of the grants and tags among them.
pub fn given(text: &str, dialect: &dyn Grammar) -> (Words, Vec<char>) {
    let (mut words, mut chars) = (Words::read(text, dialect), text.chars().collect::<Vec<char>>());
    uncommented(&mut chars, &words.tokens);
    let hint = |words: &Words| words.tokens.iter().any(|token| token.token_type == TokenType::Hint);
    while hint(&words) || unparenthesized(&mut chars, &words) {
        words = Words::read(&String::from_iter(&chars), dialect);
    }
    without_grants_and_tags(&mut chars, &words, dialect);
    (words, chars)
}

/// A branch of a set operation in parentheses, as dbt writes `create view v as ( (select ...)
/// union all (select ...) )`, which means the same without them where it holds none of [`HELD`]
/// outside its own parentheses: `chars`, whose words are `words`, with the `(` and `)` of each such
/// branch as spaces. Two faults go, in every dialect: polyglot-sql takes a first branch after a
/// view's `AS` for the view's whole query, and refuses the statement (row
/// `parenthesized_first_branch`), and it resolves no column that the clauses of a later branch read
/// (rows `filter_of_a_later_branch_in_parentheses` and `filtering_branch_in_parentheses`). A branch
/// that holds one of [`HELD`], or that begins with its own `WITH`, is left as it is, but in one pair
/// of parentheses where it has more. Whether there is any pair to read so: the words must then be
/// read anew, and may hold another.
fn unparenthesized(chars: &mut [char], words: &Words) -> bool {
    let mut found = false;
    for open in (0..words.tokens.len()).filter(|&at| words.word(at) == "(" && words.inside(at) == "SELECT") {
        let Some(close) = words.closing(open) else { break };
        let bare = words.word(open + 1) == "SELECT" && words.among(open + 1..close, &HELD).is_none();
        if branch(words, open, close) && (bare || words.closing(open + 1) == Some(close - 1)) {
            blank(chars, covered(&words.tokens[open..open + 1]));
            blank(chars, covered(&words.tokens[close..close + 1]));
            found = true;
        }
    }
    found
}

/// Whether the query in parentheses from `open` to `close` is a branch of a set operation: a later
/// one, after the words of one with those that may follow them, as in `UNION ALL BY NAME`; or the
/// first, before the words of one, where no `SELECT` and no `FROM` comes before it in the
/// parentheses that hold it, or in the text: `select ... from (select ...) union ...`, whose
/// `select ...` DuckDB may leave out, reads a derived table.
fn branch(words: &Words, open: usize, close: usize) -> bool {
    let (operations, follow) = (&HELD[..4], ["ALL", "DISTINCT", "BY", "NAME", "(", ")"]);
    let after = words.preceding(open).find(|word| !follow.contains(word));
    let read = words.preceding(open).any(|word| ["SELECT", "FROM"].contains(&word));
    after.is_some_and(|word| operations.contains(&word)) || !read && operations.contains(&words.word(close + 1))
}

/// The tree under `dialect` of `text`, what [`given`] gives for a statement, whose words are `words`,
/// as [`paired`], [`subqueried`] and [`windowed`] have it read; and, for a query that polyglot-sql
/// would read otherwise from `text`, the text from which it reads that tree: `text` with the pairs
/// of the first, or, for the others, what it writes for the tree.
pub fn parsed(
    text: &str,
    words: &Words,
    dialect: &dyn Grammar,
) -> Result<(Expression, Option<String>), polyglot_sql::Error> {
    let (tokens, paired) = paired(text, words, dialect).unzip();
    let read = tokens.map_or_else(|| dialect.parse(text), |tokens| dialect.parse_tokens(tokens, text));
    let (tree, subqueried) = subqueried(read?);
    let (tree, windowed) = windowed(tree);
    let query = if subqueried || windowed { held(tree.clone()) } else { None };
    let generated = query.map(|query| dialect.generated(&query));
    Ok((tree, generated.transpose()?.or(paired)))
}

/// The tokens and the text under `dialect` of `text`, a statement whose words are `words`, those of
/// its grants and tags among them, with each query that [`operands`] and [`arrays`] find in two more
/// pairs of parentheses, which change nothing of its meaning; none where it finds none. Each added token
/// stands at the place of the one beside it, so that every place is that of `text`.
fn paired(text: &str, words: &Words, dialect: &dyn Grammar) -> Option<(Vec<Token>, String)> {
    operands(words).chain(arrays(words)).next()?;
    let words = Words::read(text, dialect);
    let places: Vec<usize> =
        operands(&words).chain(arrays(&words)).flatten().map(|at| words.tokens[at].span.start).collect();
    let times = |place| if places.contains(&place) { 3 } else { 1 };
    let tokens = words.tokens.iter().flat_map(|token| std::iter::repeat_n(token.clone(), times(token.span.start)));
    let chars = text.chars().enumerate().flat_map(|(at, char)| std::iter::repeat_n(char, times(at)));
    Some((tokens.collect(), chars.collect()))
}

/// The `(` and the `)` of each query in parentheses of `words` that ends an expression or a join right
/// before the words of a set operation, as in `where x = (select ...) union ...`: polyglot-sql takes
/// the operation for that query's own, and the branch after it goes, in every dialect (row
/// `set_operation_after_a_subquery`), unless three pairs of parentheses hold the query. It ends one
/// after `FROM`, but that of `IS DISTINCT FROM`, `IN` or `EXISTS` with its `)`. DuckDB's query may
/// begin with its `FROM`, as the operand of `TRIM (FROM ...)`, which is no query, does.
fn operands(words: &Words) -> impl Iterator<Item = [usize; 2]> {
    let query = |at: &usize| words.word(*at) == "(" && ["SELECT", "WITH", "FROM"].contains(&words.inside(*at));
    (0..words.tokens.len()).filter(query).filter_map(|open| {
        let close = words.closing(open)?;
        let ended = ["FROM", "IN", "EXISTS", "TRIM"].contains(&words.before(0, open));
        let ended = ended && !words.follow(open.saturating_sub(2), &COMPARED);
        let taken = HELD[..4].contains(&words.word(close + 1)) && !ended && !branch(words, open, close);
        taken.then_some([open, close])
    })
}

/// The `(` and the `)` of each `ARRAY (...)` of `words` that holds a query, which polyglot-sql reads as
/// a value, and its analysis as no query, in every dialect (row `query_of_an_array`), or refuses
/// where it begins with its `WITH` or its `FROM`, unless more pairs of parentheses hold it. It reads
/// one that is in parentheses under a limit of its own, as in `array((select ...) limit 1)`, and
/// refuses it in more pairs, as it does the query that an `INSERT` or a `CREATE TABLE`, perhaps `IF
/// NOT EXISTS`, writes to a table named `array`.
fn arrays(words: &Words) -> impl Iterator<Item = [usize; 2]> {
    let array = |open: &usize| words.word(*open) == "(" && words.before(0, *open) == "ARRAY";
    const NAMED: [&str; 6] = ["INSERT", "INTO", "OVERWRITE", "TABLE", "EXISTS", "."];
    let value = |open: &usize| !NAMED.contains(&words.before(0, open - 1));
    let query = |open: &usize| ["SELECT", "WITH", "FROM"].contains(&words.inside(*open));
    (0..words.tokens.len()).filter(array).filter(value).filter(query).filter_map(|open| {
        let limited = words.word(open + 1) == "(" && HELD[4..].contains(&words.word(words.closing(open + 1)? + 1));
        (!limited).then_some([open, words.closing(open)?])
    })
}

/// `tree`, a statement's, with each set operation that an expression holds in parentheses, or that
/// is an item of an `IN`, and whose first branch is in parentheses, as in `k in ((select ... limit 1)
/// union ...)`, read as a subquery; and whether it holds one. polyglot-sql reads it as a value, and
/// its analysis no query there, in every dialect (row
/// `set_operation_in_an_in_after_a_parenthesized_branch`), unless two pairs of parentheses hold the
/// first branch, as [`twice`] writes it in the text generated for this tree.
fn subqueried(tree: Expression) -> (Expression, bool) {
    let unread = |node: &Expression| match node {
        Expression::Paren(held) => is_set_operation(&held.this),
        Expression::In(list) => list.expressions.iter().any(is_set_operation),
        _ => false,
    };
    if !tree.dfs().any(unread) {
        return (tree, false);
    }
    let read = transform_all(tree.clone(), &|node| match node {
        Expression::Paren(mut held) => {
            held.this = subquery(held.this);
            Ok(Expression::Paren(held))
        }
        Expression::In(mut list) => {
            list.expressions = list.expressions.into_iter().map(subquery).collect();
            Ok(Expression::In(list))
        }
        node => Ok(node),
    });
    (read.unwrap_or(tree), true)
}

/// `query`, where it is a set operation whose first branch is in parentheses, as the subquery that
/// holds it, that branch as [`twice`] puts it; else `query` itself.
fn subquery(mut query: Expression) -> Expression {
    match is_set_operation(&query).then(|| twice(&mut query)).flatten() {
        Some(held) => Expression::Subquery(Box::new(Subquery { this: query, ..held })),
        None => query,
    }
}

/// Puts the first branch of `query`, where it is in parentheses, in one more pair, and gives that
/// pair; none where it is in none.
fn twice(query: &mut Expression) -> Option<Subquery> {
    if let Some([first, _]) = branches(query) {
        return twice(first);
    }
    match query {
        Expression::Annotated(held) => twice(&mut held.this),
        Expression::Subquery(held) => {
            let pair = Subquery { order_by: None, limit: None, offset: None, ..(**held).clone() };
            *query = Expression::Subquery(Box::new(Subquery { this: query.clone(), ..pair.clone() }));
            Some(pair)
        }
        _ => None,
    }
}

/// `tree`, a statement's, with each window that a function names in the `WINDOW` clause of its
/// `SELECT` written out in its `OVER`, as [`written_out`] gives it; and whether it holds one that
/// needs it, as [`misses_a_window`] says.
fn windowed(tree: Expression) -> (Expression, bool) {
    if !tree.dfs().any(misses_a_window) {
        return (tree, false);
    }
    let written = transform_all(tree.clone(), &|node| {
        let Expression::Select(select) = &node else { return Ok(node) };
        let Some(windows) = select.windows.clone() else { return Ok(node) };
        transform_all(node, &|node| match node {
            Expression::WindowFunction(mut function) => {
                function.over = written_out(&function.over, &windows);
                Ok(Expression::WindowFunction(function))
            }
            node => Ok(node),
        })
    });
    (written.unwrap_or(tree), true)
}

/// Whether `node` is a `SELECT` with a function of its own, not of a query that it holds, over a
/// named window whose columns polyglot-sql's analysis does not give where the function stands, in
/// every dialect: it gives them for one in the select list alone (row
/// `window_named_outside_the_select_list`), and never those of the window that this one names, as
/// [`written_out`] says.
fn misses_a_window(node: &Expression) -> bool {
    let Expression::Select(select) = node else { return false };
    let Some(windows) = &select.windows else { return false };
    let named = |node: &Expression| match node {
        Expression::WindowFunction(function) => windows_named(&function.over, windows).count() - 1,
        _ => 0,
    };
    let read = select.expressions.iter().flat_map(in_scope).filter(|node| named(node) == 1).count();
    let distinct = select.distinct_on.iter().flatten().flat_map(in_scope);
    in_scope(node).chain(distinct).filter(|node| named(node) > 0).count() > read
}

/// `over` with its own keys and frame, else those of the first window that has some among those
/// that it names in `windows`, as [`windows_named`] gives them; it still names the one that
/// `windows` lacks, if any. polyglot-sql reads those of the first alone (row
/// `window_that_names_another`).
fn written_out(over: &Over, windows: &[NamedWindow]) -> Over {
    let overs: Vec<&Over> = windows_named(over, windows).collect();
    let partition = overs.iter().map(|over| &over.partition_by).find(|keys| !keys.is_empty());
    let order = overs.iter().map(|over| &over.order_by).find(|keys| !keys.is_empty());
    Over {
        window_name: overs.last().and_then(|over| over.window_name.clone()),
        partition_by: partition.cloned().unwrap_or_default(),
        order_by: order.cloned().unwrap_or_default(),
        frame: overs.iter().find_map(|over| over.frame.clone()),
        alias: over.alias.clone(),
    }
}

/// In Snowflake, `COPY GRANTS` after `CLUSTER BY (...)`, and `WITH TAG (...)`, which
/// polyglot-sql refuses in a `CREATE` (row `snowflake_grants_and_tags`): `chars`, whose
/// words are `words`, with each before the statement's first `AS` outside parentheses as spaces, a
/// tag's list with it; neither bears on lineage. A CTE named `tag` after that `AS`, and every other
/// dialect's text, are left as they are.
fn without_grants_and_tags(chars: &mut [char], words: &Words, dialect: &dyn Grammar) {
    if dialect.polyglot() != DialectType::Snowflake || words.word(0) != "CREATE" {
        return;
    }
    for at in 0..words.outside(&["AS"]).unwrap_or(words.tokens.len()) {
        let clustered = || (0..at).any(|before| words.word(before) == "CLUSTER");
        let end = if words.follow(at, &["COPY", "GRANTS"]) && clustered() {
            Some(at + 1)
        } else if words.follow(at, &["WITH", "TAG", "("]) {
            words.closing(at + 2)
        } else {
            None
        };
        if let Some(end) = end {
            blank(chars, covered(&words.tokens[at..end + 1]));
        }
    }
}

/// T-SQL's alias written as a national string before its expression, `N'<name>' =
/// <expression>` in a select list, which SQL Server reads as an alias of the string's text, a
/// form that its documentation lists among deprecated features, and which polyglot-sql reads
/// as a comparison (row `tsql_national_string_alias_before_its_expression`): `tree`, a
/// piece's, or else `statement`, with each such item as `<expression> AS [<name>]`; `tree`
/// itself where no item is one, and in any other dialect. A piece so rewritten is read from
/// its generated text, as a view's is.
pub fn strings_aliased(tree: Option<Expression>, statement: &Expression, dialect: &dyn Grammar) -> Option<Expression> {
    if dialect.polyglot() != DialectType::TSQL {
        return tree;
    }
    let named = |item: Expression| {
        let Expression::Eq(comparison) = &item else { return item };
        let Expression::Literal(literal) = &comparison.left else { return item };
        let Literal::NationalString(text) = literal.as_ref() else { return item };
        Expression::Alias(Box::new(Alias::new(comparison.right.clone(), Identifier::quoted(text))))
    };
    let original = tree.clone().unwrap_or_else(|| statement.clone());
    let rewritten = transform_all(original.clone(), &|expression| match expression {
        Expression::Select(mut select) => {
            select.expressions = select.expressions.into_iter().map(&named).collect();
            Ok(Expression::Select(select))
        }
        expression => Ok(expression),
    });
    rewritten.ok().filter(|rewritten| *rewritten != original).or(tree)
}

/// Each table of one part in `query`, read from `sql`, whose scopes are `all`, that the dialect
/// keeps apart from a CTE of the query but whose name's text is the CTE's, as `"C"` beside `with c
/// as (...)` in PostgreSQL, which polyglot-sql's scopes, built under the dialect, take for the CTE,
/// comparing names ignoring ASCII case in every dialect but Snowflake, where tobilg/polyglot#576
/// made them exact (row `postgresql_quoted_name_beside_a_cte_in_a_scope`): a gap,
/// `ambiguous_relation`, so that the write is not traced. [`Name::apart_by_case`] ignores more than
/// ASCII case: at most more gaps.
pub fn taken_for_ctes(query: &Expression, all: &[Scoped], sql: &Sql) -> Vec<Gap> {
    if sql.dialect.polyglot() == DialectType::Snowflake {
        return Vec::new();
    }
    let (tables, mut gaps) = (tables_of_one_part(query), Vec::new());
    for Scoped { scope, .. } in all {
        let Expression::Cte(cte) = &scope.expression else { continue };
        for table in &tables {
            let (name, alias) = (sql.name(&table.name), sql.name(&cte.alias));
            if name.zip(alias).is_some_and(|(name, alias)| name.apart_by_case(&alias)) {
                let detail = format!("{} and the CTE {}", table.name.name, cte.alias.name);
                gaps.push(Gap::of(GapReason::AmbiguousRelation, None, detail));
            }
        }
    }
    gaps
}

/// A `*` over a join that merges keys, which polyglot-sql expands with each key at its
/// first place in every dialect, where Snowflake, PostgreSQL, Redshift and Databricks list
/// the keys first (row `star_order_over_using`): `order`, but none for outputs `mapped` by
/// position, a contribute write's or a column list's, where its query's own outputs, as
/// `sql` names them, keys first by the dialect, are not the projections of `analysis` in
/// their order by [`Name::reported_as`], an output that the query does not name compared
/// with none.
pub fn unswapped(
    order: Option<Vec<usize>>,
    mapped: bool,
    sql: &Sql,
    query: &Expression,
    analysis: &QueryAnalysis,
) -> Option<Vec<usize>> {
    if !mapped {
        return order;
    }
    let names = named(query, &[], sql).unwrap_or_default();
    let projections = &analysis.projections;
    let alike = names
        .iter()
        .zip(projections)
        .all(|(name, projection)| name.as_ref().is_none_or(|name| projected_as(projection, name)));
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
    dialect: &dyn Grammar,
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
/// `order`, but none where such a list renames such a `*` in one of `all`, the scopes of
/// `query`, in the `WITH` of a set operation too.
pub fn order_without_cte_lists(
    order: Option<Vec<usize>>,
    query: &Expression,
    all: &[Scoped],
    dialect: &dyn Grammar,
) -> Option<Vec<usize>> {
    let keyed = dialect.keys_first() && holds_merged_star(query);
    let renamed = |scoped: &Scoped| {
        let Expression::Cte(cte) = &scoped.scope.expression else { return false };
        let mut selects = cte.this.dfs().filter_map(Expression::as_select);
        let starred = cte.this.as_select().is_some_and(star_listed) || keyed && selects.any(star_listed);
        !cte.columns.is_empty() && starred
    };
    order.filter(|_| !all.iter().any(renamed))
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

/// The function of `item`, an item of a select list, where it is a function of `*` alone,
/// aliased, as `hash(*) as h`, which polyglot-sql may trace where it traces no other function
/// of `*` (row `star_argument_other_functions`).
fn star_alone(item: &Expression) -> Option<&Function> {
    let Expression::Alias(alias) = item else { return None };
    let Expression::Function(function) = &alias.this else { return None };
    matches!(function.args.as_slice(), [Expression::Star(_)]).then_some(function)
}

/// polyglot-sql's analysis resolves a column by folding case, where the dialect tells two
/// names apart by it, to a column that its relation has only so (row
/// `columns_apart_by_case`): the ends of a query whose scopes are `all`, read from `sql`, onto
/// which it may fold a column at an error of the validation, one of `errors`: the columns, apart
/// from it by case alone, of each relation that it may read, its qualifier's, else any, in its own
/// scope and in each that holds it, outwards, as a correlated reference reads an enclosing
/// `SELECT`'s. A CTE's body and a plain derived table are so matched against the enclosing query's
/// relations too, which they cannot read: a gap in place of such an edge, never a wrong edge. Each
/// end comes with the column's name; `Reach::end_of` gives no edge from these ends.
pub fn folded(errors: &[ValidationError], all: &[Scoped], sql: &Sql) -> Vec<(End, Name)> {
    let starts: Vec<Option<usize>> = errors.iter().map(|error| error.start).collect();
    if starts.is_empty() {
        return Vec::new();
    }
    let mut ends = Vec::new();
    for Scoped { path, scope, .. } in all {
        for expression in in_scope(query_of(scope)) {
            let Expression::Column(column) = expression else { continue };
            let (Some(span), Some(name)) = (column.name.span, sql.name(&column.name)) else {
                continue;
            };
            if !starts.contains(&Some(span.start)) {
                continue;
            }
            let held = all.iter().filter(|other| other.path.holds(path));
            let read = held.flat_map(|other| relations_of(other.scope, sql));
            // A qualifier as the engine folds it.
            let qualified =
                read.filter(|(known, _)| column.table.as_ref().is_none_or(|table| known.reported_as(&table.name)));
            ends.extend(ends_apart_by_case(qualified, &name, sql));
        }
    }
    ends
}

/// The same fault for a key of a join's `USING`, a name and not a column, which `folded`
/// does not walk (row `columns_apart_by_case`): the ends of a query whose scopes are `all`, read
/// from `sql`, that the engine resolves a key to by folding case: those of the columns, apart from
/// the key by case alone, of the relations on either side of its join, those that the `SELECT`
/// reads before the join and the one that it joins; each with the key's name.
pub fn folded_keys(all: &[Scoped], sql: &Sql) -> Vec<(End, Name)> {
    let mut ends = Vec::new();
    for Scoped { scope, .. } in all {
        let Expression::Select(select) = query_of(scope) else { continue };
        let (read, mut sides): (Vec<_>, Vec<_>) = (relations_of(scope, sql).collect(), Vec::new());
        for (at, source) in sources(select) {
            if let Expression::Table(table) = source {
                sides.extend(read.iter().filter(|(known, _)| known.reported_as(&known_by(table).name)).cloned());
            }
            for name in at.map_or_else(Vec::new, |at| sql.using(&select.joins[at])) {
                ends.extend(ends_apart_by_case(sides.iter().cloned(), &name, sql));
            }
        }
    }
    ends
}

/// The same fault for a `NATURAL` join, which merges the columns of one name on its two
/// sides, and which the engine takes to merge two columns apart by case alone (row
/// `columns_apart_by_case`): the ends of a query whose scopes are `all`, read from `sql`, of the
/// columns of the relations that a `SELECT` with a `NATURAL` join reads, each apart by case alone
/// from another of them, each with that one's name.
pub fn folded_natural(all: &[Scoped], sql: &Sql) -> Vec<(End, Name)> {
    let mut ends = Vec::new();
    for Scoped { scope, .. } in all {
        let Expression::Select(select) = query_of(scope) else { continue };
        if !select.joins.iter().any(natural) {
            continue;
        }
        let read: Vec<_> = relations_of(scope, sql).collect();
        for (_, relation) in &read {
            let Some((_, columns)) = sql.columns(relation) else { continue };
            for name in columns {
                ends.extend(ends_apart_by_case(read.iter().cloned(), name, sql));
            }
        }
    }
    ends
}

/// polyglot-sql reads a derived table's column list over its query, and resolves a column
/// that the list does not name through to the query's relations, as if the list renamed
/// nothing (row `derived_column_list_hides_names`), so that no gap can stand for it: the
/// messages of the errors of the validation, `errors`, at a column that a relation lacks,
/// `E201`, where `query` holds a derived table's column list, which keep refusing the
/// write, as at the base. Which list a column reads is not looked up, so one that its list
/// names, which the validation does not find over a `*`, keeps refusing too.
pub fn unlisted(errors: &[ValidationError], query: &Expression) -> Vec<String> {
    let listed = query.dfs().any(|item| {
        let Expression::Subquery(subquery) = item else { return false };
        !subquery.column_aliases.is_empty()
    });
    let kept = errors.iter().filter(|error| listed && error.code == "E201");
    kept.map(|error| error.message.clone()).collect()
}

/// The ends of the columns of `relations`, those that the catalog of `sql` knows, apart
/// from `name` by case alone, each with `name`.
fn ends_apart_by_case(
    relations: impl Iterator<Item = (Name, RelationName)>,
    name: &Name,
    sql: &Sql,
) -> Vec<(End, Name)> {
    let mut ends = Vec::new();
    for (_, relation) in relations {
        let Some((known, columns)) = sql.columns(&relation) else { continue };
        let apart: Vec<Name> = columns.iter().filter(|other| other.apart_by_case(name)).cloned().collect();
        ends.extend(End::of_columns(known, &apart).into_iter().map(|end| (end, name.clone())));
    }
    ends
}

/// polyglot-sql does not read a pivot or an unpivot that follows a join, which it keeps in
/// the join with no input (row `pivot_after_a_join`); gives the columns of one over another,
/// or over a join in parentheses, no relation (row `pivots_over_a_pivot_or_a_join`); reads a
/// DuckDB `PIVOT` or `UNPIVOT` statement inside a query, or a Redshift `UNPIVOT` of a `SUPER`
/// value, neither of which has a `FOR`, as nothing (row `duckdb_pivot_statement_in_a_query`;
/// its validation refuses the second first, row `redshift_super_unpivot`); and reads a name
/// that a list of columns after the alias of a pivot or an unpivot gives through the list, in
/// what it reads (row `pivot_column_list_hides_names`). A gap, `analysis_failed`, for each
/// such pivot or unpivot of `query`, so that the write is not traced.
pub fn unread_pivots(query: &Expression) -> Vec<Gap> {
    let unread = |node: &&Expression| {
        let (input, listed, no_for) = match node {
            Expression::Pivot(pivot) => (&pivot.this, !pivot.alias_columns.is_empty(), pivot.fields.is_empty()),
            Expression::Unpivot(unpivot) => (&unpivot.this, !unpivot.alias_columns.is_empty(), false),
            _ => return false,
        };
        let unread_input = matches!(
            input,
            Expression::Null(_) | Expression::Pivot(_) | Expression::Unpivot(_) | Expression::JoinedTable(_)
        );
        unread_input || listed || no_for
    };
    failed(query, unread, "the engine does not read this PIVOT or UNPIVOT")
}

/// polyglot-sql names the columns of a pivot whose aggregate has an alias otherwise than
/// Snowflake, which adds the alias to each value's text inside its quotes (row
/// `pivot_aggregate_alias`): a gap, `analysis_failed`, for each such pivot of `query`, so that
/// the write is not traced.
pub fn misnamed_pivots(query: &Expression) -> Vec<Gap> {
    let misnamed = |node: &&Expression| match node {
        Expression::Pivot(pivot) => pivot.expressions.iter().any(|aggregate| matches!(aggregate, Expression::Alias(_))),
        _ => false,
    };
    failed(query, misnamed, "the engine misnames the columns of this PIVOT")
}

/// polyglot-sql's analysis takes a column's name apart by case alone from the column of a
/// pivot's value, as [`Grammar::name_of_pivot_value`] names it, or from an unpivot's name or value
/// column, for that column, which its validation does not check (row
/// `pivot_columns_apart_by_case`), as `"q1"` for the column `Q1` of `'Q1' as q1` in Snowflake;
/// so too under PostgreSQL's dialect, which has no `PIVOT` or `UNPIVOT` but under which
/// polyglot-sql parses them, as `"Q1"` for `q1`. A gap, `analysis_failed`, where a pivot or an
/// unpivot of `query`, read from `sql`, has such a column, so that the write is not traced.
/// Every column that the write reads is matched, not only one read through the pivot, and no
/// alias, which reads nothing: a gap in place of edges, never a wrong edge.
pub fn folded_pivot_columns(query: &Expression, sql: &Sql) -> Vec<Gap> {
    let column = |node: &Expression| {
        let Expression::Column(column) = node else { return None };
        sql.name(&column.name)
    };
    let named: Vec<Name> = query.dfs().filter_map(column).collect();
    let folded = |node: &Expression| {
        let columns = added_columns(node, sql).unwrap_or_default();
        columns.iter().flatten().any(|column| named.iter().any(|other| other.apart_by_case(column)))
    };
    let gap = Gap::of(GapReason::AnalysisFailed, None, "the engine takes a name apart by case for a column of a pivot");
    query.dfs().any(folded).then_some(gap).into_iter().collect()
}

/// polyglot-sql's validation does not check a column that a pivot or an unpivot gives, which
/// its analysis then resolves by folding case, as elsewhere (row
/// `columns_apart_by_case_through_a_pivot`): the ends of a query whose scopes are `all`, read from
/// `sql`, of the columns of the relations that a `SELECT` with a pivot or an unpivot among its
/// sources reads, in its scope or in one that it holds, as the query under a pivot, apart by case
/// alone from a column that the `SELECT` names, each with that column's name; `Reach::end_of` gives
/// no edge from them. A `SELECT` around it, through a CTE or a derived table, needs none: the
/// analysis does not fold a name there, and `Reach::end_of` gives a gap. Nor does a subquery that
/// the `SELECT` holds, for a relation's column: in its select list
/// the analysis resolves no column through the pivot, folded or exact, which gets a gap; in a
/// filter it folds the name to a column that the pivot groups by, which decides every row already,
/// so that the edge is right and the gap alone is missing. A name apart by case from a pivot's own
/// column is [`folded_pivot_columns`]'s. Every relation of those scopes is matched, not only what
/// the pivot reads, so that a column named exactly loses its edges too where another of them has a
/// column apart from it by case alone: a gap in place of an edge, never a wrong edge.
pub fn folded_through_pivots(all: &[Scoped], sql: &Sql) -> Vec<(End, Name)> {
    let mut ends = Vec::new();
    for Scoped { path, scope, .. } in all {
        let Expression::Select(select) = query_of(scope) else { continue };
        if !sources(select).any(|(_, source)| matches!(source, Expression::Pivot(_) | Expression::Unpivot(_))) {
            continue;
        }
        let held = all.iter().filter(|other| path.holds(&other.path));
        let read: Vec<_> = held.flat_map(|other| relations_of(other.scope, sql)).collect();
        for expression in in_scope(query_of(scope)) {
            let Expression::Column(column) = expression else { continue };
            let Some(name) = sql.name(&column.name) else { continue };
            ends.extend(ends_apart_by_case(read.iter().cloned(), &name, sql));
        }
    }
    ends
}

/// polyglot-sql drops a column of a pivot's aggregate that what the pivot reads lacks, where it
/// reads a derived table or a CTE, though its validation reports `E201` at it, among `errors`;
/// over a relation it gives the column as an unknown reference (row
/// `pivot_input_lacks_a_column`). A gap, `unresolved_reference`, for each such column of a pivot
/// of `query`, read from `sql`, on each of `outputs` named as a pivoted column, one that the
/// pivot's `IN` names, whose projection in `analysis`, at its index in `order`, reads only
/// resolved references, so that none gets a second gap where the engine gives one; one gap with
/// no column where no output column is named as a pivoted column.
pub fn dropped_through_pivots(
    errors: &[ValidationError],
    query: &Expression,
    sql: &Sql,
    analysis: &QueryAnalysis,
    order: &[usize],
    outputs: &[Name],
) -> Vec<Gap> {
    let mut gaps = Vec::new();
    for expression in query.dfs() {
        let Expression::Pivot(pivot) = expression else { continue };
        let Some(pivoted) = added_columns(expression, sql) else { continue };
        let lacked = pivot.expressions.iter().flat_map(Expression::dfs).find_map(|item| {
            let Expression::Column(column) = item else { return None };
            let start = column.name.span?.start;
            errors.iter().any(|error| error.code == "E201" && error.start == Some(start)).then_some(&column.name.name)
        });
        let Some(lacked) = lacked else { continue };
        let named: Vec<usize> = (0..outputs.len()).filter(|at| pivoted.contains(&Some(outputs[*at].clone()))).collect();
        // A column whose projection reads an unresolved reference has the engine's gap already.
        let columns = named.iter().filter_map(|at| {
            let upstream = &analysis.projections[order[*at]].upstream;
            let resolved = upstream.iter().all(|reference| reference.confidence == ReferenceConfidence::Resolved);
            resolved.then_some(Some(outputs[*at].clone()))
        });
        let none = named.is_empty().then_some(None);
        let detail = format!("{lacked}, which what the PIVOT reads lacks, of its aggregate");
        gaps.extend(columns.chain(none).map(|column| Gap::of(GapReason::UnresolvedReference, column, &*detail)));
    }
    gaps
}

/// polyglot-sql gives the join's use of a key of `USING` no reference on the side that lacks
/// it, only the side that has it, or none, having fixed tobilg/polyglot#569 in its
/// validation alone (row `using_key_that_a_side_lacks`): a gap,
/// `unresolved_reference`, for each key of a join of a query whose scopes are `all`, read from
/// `sql`, that what the `SELECT` reads before the join, or what the join reads, lacks, or whose
/// columns are unknown to [`source_columns`], but for a relation unknown to the catalog, whose gap
/// says so.
pub fn keys_a_side_lacks(all: &[Scoped], sql: &Sql) -> Vec<Gap> {
    let mut gaps = Vec::new();
    for Scoped { scope, .. } in all {
        let Expression::Select(select) = query_of(scope) else { continue };
        let (ctes, mut left): (Vec<_>, Result<Vec<Option<Name>>, Option<String>>) =
            (ctes_in_scope(scope).collect(), Ok(Vec::new()));
        for (at, source) in sources(select) {
            let right = source_columns(source, &ctes, sql);
            // A side lacks a key, or its columns are unknown, its relation known.
            let lacks = |key: &&Identifier| {
                let name = sql.name(key);
                [&left, &right]
                    .into_iter()
                    .any(|side| side.as_ref().map_or_else(Option::is_none, |columns| !columns.contains(&name)))
            };
            let keys = at.map_or(&[][..], |at| &select.joins[at].using[..]);
            gaps.extend(keys.iter().filter(lacks).map(|key| {
                let detail = format!("{} of USING: a side lacks it, or its columns are unknown", key.name);
                Gap::of(GapReason::UnresolvedReference, None, detail)
            }));
            left = [left, right].into_iter().collect::<Result<Vec<_>, _>>().map(|sides| sides.concat());
        }
    }
    gaps
}

/// polyglot-sql resolves nothing for a function called as an item of a `FROM` or a join, but
/// Snowflake's `TABLE` and `IDENTIFIER`, which it reads (row `table_function_sources`): a gap,
/// `unattributed_use`, for each such function of `tree`, a piece's tree in `text`, the text of
/// its statement, named as `text` spells it by its tokens under `dialect`, whatever their kind,
/// whose texts are the engine's name's parts, ignoring case, joined by `.`, then the call's `(`:
/// the last such run before the function's alias, else the first; by the engine's name where
/// none is.
pub fn unread_functions((text, tree): (&str, &Expression), dialect: &dyn Grammar) -> Vec<Gap> {
    let calls: Vec<_> = tree.dfs().filter_map(Expression::as_select).flat_map(table_function_calls).collect();
    let tokens = if calls.is_empty() { Vec::new() } else { dialect.tokens(text).unwrap_or_default() };
    let chars: Vec<char> = text.chars().collect();
    let spelled = |(name, alias): (String, Option<&Identifier>)| {
        let (called, width) = (format!("{}(", name.to_lowercase()), 2 * name.split('.').count());
        let end = alias.and_then(|alias| alias.span).map_or(chars.len(), |span| span.start);
        let mut runs = tokens.windows(width).filter(|window| {
            let spelled: String = window.iter().map(|token| token.text.to_lowercase()).collect();
            window[width - 1].span.end <= end && spelled == called
        });
        let found = if alias.is_some() { runs.next_back() } else { runs.next() };
        let Some(window) = found else { return name };
        String::from_iter(&chars[window[0].span.start..window[width - 2].span.end])
    };
    let gap = |call| {
        let mut gap = Gap::of(GapReason::UnattributedUse, None, "a table function, which the tool does not read");
        gap.relation = Some(spelled(call));
        gap
    };
    calls.into_iter().map(gap).collect()
}

/// The same fault: `errors`, of `query` read from `sql`, without each `E222` at a column that
/// the alias of such a function qualifies, the function a source of the column's own query or
/// of a query that holds it but a CTE, which would refuse the write (row
/// `table_function_sources`).
pub fn without_function_columns(errors: Vec<ValidationError>, query: &Expression, sql: &Sql) -> Vec<ValidationError> {
    // Each alias that reads as a name, so that a qualifier that does not matches none.
    let named = |(_, alias): (String, Option<&Identifier>)| sql.name(alias?);
    let mut qualified = Vec::new();
    for holder in query.dfs() {
        let Some(select) = holder.as_select() else { continue };
        let aliases: Vec<_> = table_function_calls(select).into_iter().filter_map(named).map(Some).collect();
        if aliases.is_empty() {
            continue;
        }
        // The columns of the query whose sources the functions are, and of the queries that it
        // holds, but its CTEs, which are the statement's and do not see its sources.
        let seeing = Expression::Select(Box::new(Select { with: None, ..select.clone() }));
        for expression in seeing.dfs() {
            let Expression::Column(column) = expression else { continue };
            let Some(qualifier) = &column.table else { continue };
            if aliases.contains(&sql.name(qualifier)) {
                qualified.push(qualifier.span.map(|span| span.start));
            }
        }
    }
    errors.into_iter().filter(|error| error.code != "E222" || !qualified.contains(&error.start)).collect()
}

/// The functions called as sources of a `FROM` or a join of `select`, but Snowflake's `TABLE`
/// and `IDENTIFIER`, each with its name as polyglot-sql joins its parts and its alias, if any.
fn table_function_calls(select: &Select) -> Vec<(String, Option<&Identifier>)> {
    let calls = sources(select).filter_map(|(_, source)| {
        let (call, alias) = match source {
            Expression::Alias(alias) => (&alias.this, Some(&alias.alias)),
            source => (source, None),
        };
        let name = match call {
            Expression::Function(function) => function.name.clone(),
            Expression::OpenJSON(_) => "OPENJSON".to_string(),
            _ => return None,
        };
        (!["TABLE", "IDENTIFIER"].contains(&&*name.to_uppercase())).then_some((name, alias))
    });
    calls.collect()
}

/// polyglot-sql reads a table through the list of columns after its alias as if the list
/// renamed none (row `table_column_list_hides_names`): a gap, `analysis_failed`, for each table
/// of `query` with such a list, so that the write is not traced.
pub fn listed_tables(query: &Expression) -> Vec<Gap> {
    let listed = |item: &&Expression| matches!(item, Expression::Table(table) if !table.column_aliases.is_empty());
    failed(query, listed, "the engine reads a table's columns through its alias's column list")
}

/// polyglot-sql keeps no place of a derived table of `VALUES` (row `values_step_place`), and a
/// name that its rows read lies inside the `SELECT` around it: the offset of the last `VALUES`
/// of `tokens` before the alias of the derived table at `path` among `scopes`, where its query
/// is a `Values`, which opens it; none for another step, or one without an alias.
pub fn unplaced_values(scopes: &[Scoped], path: &ScopePath, tokens: &[Token]) -> Option<usize> {
    let (parent, ScopeKind::DerivedTable, at) = path.steps().next_back()? else { return None };
    let parent = scopes.iter().find(|other| other.path == parent)?.scope;
    let Expression::Values(_) = &parent.derived_table_scopes.get(at)?.expression else { return None };
    let alias = alias_of(parent, at)?.span?.start;
    let before = &tokens[..first_at(tokens, alias)];
    before.iter().rfind(|token| token.token_type == TokenType::Values).map(|token| token.span.start)
}

/// The one projection other than the one at its index that names `output`, as polyglot-sql
/// lists a `*` over a join that merges keys with each key where it stands first in every
/// dialect, where Snowflake, PostgreSQL, Redshift and Databricks list the merged keys first
/// (row `star_order_over_using`); none where no other projection, or more than one, does.
pub fn reordered(projections: &[ProjectionFact], output: &Name) -> Option<usize> {
    let mut others = (0..projections.len()).filter(|at| projected_as(&projections[*at], output));
    match (others.next(), others.next()) {
        (Some(at), None) => Some(at),
        _ => None,
    }
}

/// A gap, `unattributed_use`, where `query`, read from `text`, holds a `*` as a function's argument
/// that `analysis` does not trace: polyglot-sql gives such a function no upstream (#556), but
/// where the function of `*` alone is a column of the outermost select list, as Snowflake's
/// `object_construct(*)`, and its projection reads the columns that the `*` reads, or one of a
/// CTE's that [`traced_in_ctes`] finds, where Snowflake's `ARRAY_CONSTRUCT(*)` and Databricks's
/// `struct(*)` read every column of the `*` too (row `star_argument_other_functions`);
/// `count(*)` holds no `*`.
pub fn wildcard_arguments(query: &Expression, analysis: &QueryAnalysis, text: &str) -> Option<Gap> {
    let starred = |node: &&Expression| matches!(node, Expression::Function(function) if function.args.iter().any(|arg| matches!(arg, Expression::Star(_))));
    let list = query.as_select().map_or(&[][..], |select| &select.expressions[..]);
    let traced = |&(at, item): &(usize, &Expression)| {
        star_alone(item).is_some()
            && !list[..at].iter().any(|before| matches!(before, Expression::Star(_)))
            && analysis.projections.get(at).is_some_and(|projection| !projection.upstream.is_empty())
    };
    let counted = list.iter().enumerate().filter(traced).count() + traced_in_ctes(query, analysis, text);
    (query.dfs().filter(starred).count() > counted)
        .then(|| Gap::of(GapReason::UnattributedUse, None, "the engine does not trace a * as a function's argument"))
}

/// The relations that Snowflake's `IDENTIFIER('<name>')` names by its one string literal in a
/// `FROM` or a join of `query`, read from `sql`, which polyglot-sql scopes as a table whose
/// parts have no place in the SQL, so that its name cannot be spelled as the SQL spells it (row
/// `snowflake_identifier_literal`).
pub fn identifier_literals<'a>(query: &'a Expression, sql: &'a Sql) -> impl Iterator<Item = RelationName> + 'a {
    let selects = query.dfs().filter_map(Expression::as_select);
    selects.flat_map(sources).filter_map(|(_, source)| {
        let Expression::Function(function) = (match source {
            Expression::Alias(alias) => &alias.this,
            source => source,
        }) else {
            return None;
        };
        let [Expression::Literal(literal)] = function.args.as_slice() else { return None };
        let Literal::String(text) = literal.as_ref() else { return None };
        function
            .name
            .eq_ignore_ascii_case("identifier")
            .then(|| sql.dialect.relation_spelled(text, sql.defaults).ok())?
    })
}

/// A gap, `ambiguous_relation`, for each two of `known`, the known relations that a write
/// reads, which differ although polyglot-sql's text for one is the other's, as `"s"` and `s`
/// in Snowflake: its facts name relations without their quotes (row
/// `snowflake_quoted_relations_apart`). [`RelationName::apart_by_case`], the predicate of this
/// its one caller, goes with it, and its item of Relation's operations.
pub fn ambiguous_relations<'a>(known: &'a [&RelationName]) -> impl Iterator<Item = Gap> + 'a {
    (known.iter().enumerate())
        .flat_map(|(at, one)| {
            known[at + 1..].iter().filter(|other| one.apart_by_case(other)).map(move |other| (one, other))
        })
        .map(|(one, other)| Gap::of(GapReason::AmbiguousRelation, None, format!("{one} and {other}")))
}

/// The offset of the word that opens a step, a derived table, a subquery or a branch, whose first
/// name is at `offset` in the text of `words`: its `SELECT`, or the `FROM` with which DuckDB's may
/// begin, where polyglot-sql's scope of such a step has no place (rows `step_place`,
/// `subquery_place`, `branch_place`). It is the first of the two in the text that holds the name, as
/// [`Words::start`] says where it begins, else in the one that holds that text, and so on: a `FROM`
/// alone opens a query where the text begins with it, with a `WITH`, or with the `INSERT` or the
/// `CREATE` that the query is for, but for `TRIM (FROM ...)`, which holds none.
pub fn unplaced_queries(words: &Words, offset: usize) -> Option<usize> {
    let mut end = words.at(offset);
    loop {
        let start = words.start(end);
        let begins = ["FROM", "WITH", "ALL", "DISTINCT", "BY", "INSERT", "CREATE"].contains(&words.word(start));
        let begins = begins && !words.follow(start.saturating_sub(2), &["TRIM", "("]);
        match words.among(start..end, &["SELECT", "FROM"]) {
            Some(first) if begins || words.word(first) == "SELECT" => return Some(words.tokens[first].span.start),
            _ if start == 0 => return None,
            _ => end = start - 1,
        }
    }
}

/// polyglot-sql's message for the token after a complete statement, once its parse is done:
/// `Parser::parse` raises it there alone.
const BOUNDARY: &str = "Invalid expression / Unexpected token";

/// The token of `tokens` at which polyglot-sql stops after a complete statement, by its
/// message, [`BOUNDARY`], in `parsed`, the parse of a window that starts at `start`: T-SQL ends
/// a statement with `;` or none, where polyglot-sql parses one statement only when `;` or the
/// end of the text follows it (row `tsql_statement_without_semicolon`). It relies on 0.14.6's
/// wording of that message.
pub fn stop(parsed: &Result<Expression, polyglot_sql::Error>, start: usize, tokens: &[Token]) -> Option<usize> {
    let Err(polyglot_sql::Error::Parse { message, start: at, .. }) = parsed else { return None };
    (message == BOUNDARY).then(|| first_at(tokens, start + at))
}

/// The names of `columns`, the column list of the view `view`, read from the tokens of
/// `sql` that follow its name, since the parser keeps neither their spans nor their
/// quotes: the token that opens each item of the list; none for no list (row
/// `view_column_list`).
pub fn view_columns(columns: &[ViewColumn], view: &TableRef, sql: &Sql) -> Result<Option<Vec<Name>>, String> {
    if columns.is_empty() {
        return Ok(None);
    }
    let words = Words::read(sql.text, sql.dialect);
    let named = view.name.span.map_or(0, |span| words.at(span.end));
    let Some(open) = (named..words.tokens.len()).find(|&at| words.word(at) == "(") else { return Ok(Some(Vec::new())) };
    let closed = words.closing(open).unwrap_or(words.tokens.len());
    let opens =
        |at: &usize| *at == open + 1 || words.word(at - 1) == "," && words.depth(at - 1) == words.depth(open) + 1;
    let names = (open + 1..closed).filter(opens).map(|at| {
        let Token { text, span, token_type, .. } = &words.tokens[at];
        let (name, quoted, span) = (text.clone(), *token_type == TokenType::QuotedIdentifier, Some(*span));
        let identifier = Identifier { name, quoted, trailing_comments: Vec::new(), span };
        sql.name(&identifier).ok_or_else(|| text.clone())
    });
    names.collect::<Result<_, _>>().map(Some)
}

/// polyglot-sql's analysis gives a projection's references without the steps that their
/// paths cross, those steps' sides or their branches, which its lineage gives, one output
/// column at a time (rows `inner_using_key`, `filtering_branch` and
/// `reference_through_a_cte_column`): the engine's lineage of each output column at
/// `indices`, read from `read`, the query that the engine reads, against `schema`; none for
/// a column whose lineage fails, and for each where `read` is none. `Reach::with_outputs`
/// asks for it under its condition, which goes with it.
pub fn lineages<'a>(
    read: Option<&Expression>,
    indices: impl Iterator<Item = &'a usize>,
    schema: &MappingSchema,
    polyglot: DialectType,
) -> Vec<Option<LineageNode>> {
    let lineage = |index: &usize| {
        tracing::trace_span!("lineage_at_with_schema")
            .in_scope(|| lineage_at_with_schema(*index, read?, Some(schema), Some(polyglot), false).ok())
    };
    indices.map(lineage).collect()
}

/// polyglot-sql's lineage gives the second branch of an `INTERSECT` or an `EXCEPT`, which
/// decides the rows that the first branch gives, as a value of the output column, a copy or
/// a derive (row `filtering_branch`): rows, for `node`, a step of the lineage, in that
/// branch; none for any other step. `Reach`'s member `filtering`, the test of `Reach::of`
/// that sets it, and its part of the condition of `Reach::with_outputs` go with it.
pub fn filtering_kind(node: &LineageNode) -> Option<Kind> {
    let filtering = node.set_branch.filter(|branch| branch.ordinal == 1 && branch.operator != SetOperator::Union);
    filtering.map(|_| Kind::Rows)
}

/// polyglot-sql's lineage takes the key that an inner join's `USING` or `NATURAL` merges,
/// the `COALESCE` of its two sides, for a value derived from each, where SQL's named columns
/// join makes it each side's (row `inner_using_key`): for `item`, an item of a `SELECT`'s
/// list, the column that it names with each column that it reads bare, and whether an
/// expression around that column computes the item; for an unqualified `*`, each of
/// `columns`, the columns of the `SELECT`'s sources, as itself.
pub fn listed_reads(item: &Expression, columns: &[(Name, Vec<usize>)], sql: &Sql) -> Vec<(Name, Name, bool)> {
    match item {
        Expression::Star(star) if star.table.is_none() => {
            columns.iter().map(|(column, _)| (column.clone(), column.clone(), false)).collect()
        }
        Expression::Alias(alias) => {
            let named = name(item, sql);
            let computed = Kind::expressed(&alias.this) != Kind::Copy;
            let read = in_scope(&alias.this).filter_map(|node| bare_read(node, sql));
            read.filter_map(|read| Some((named.clone()?, read, computed))).collect()
        }
        column => {
            let named = name(column, sql);
            named.zip(bare_read(column, sql)).map(|(named, read)| (named, read, false)).into_iter().collect()
        }
    }
}

/// The column that `expression` reads unqualified; none for any other expression.
fn bare_read(expression: &Expression, sql: &Sql) -> Option<Name> {
    match expression {
        Expression::Column(column) if column.table.is_none() => sql.name(&column.name),
        _ => None,
    }
}

/// The same fault (row `inner_using_key`): the keys that the joins of `select`, in the scope
/// at `path`, of the CTE or the derived table `owner`, none for the outermost, merge among
/// `columns`, the columns of its sources as [`crate::engine::naming::joined`] gives them, for each
/// of `listed`, as [`listed_reads`] gives them, by the column that it reads. `Reach`'s member
/// `keys`, which `Reach::keys` fills, and its part of the condition of `Reach::with_outputs` go
/// with it.
pub fn merged_keys(
    select: &Select,
    path: &ScopePath,
    owner: Option<&Name>,
    columns: &[(Name, Vec<usize>)],
    listed: Vec<(Name, Name, bool)>,
    sql: &Sql,
) -> Vec<Key> {
    let right = |join: &Join| match &join.this {
        Expression::Table(table) => sql.relation(table),
        _ => None,
    };
    let unplaced = [ScopeKind::Subquery, ScopeKind::TableFunction, ScopeKind::Branch];
    let placed = !path.steps().any(|(_, kind, _)| unplaced.contains(&kind));
    let mut keys = Vec::new();
    for (named, read, computed) in listed {
        let merged = columns.iter().filter(|(column, _)| *column == read).flat_map(|(_, joins)| joins);
        keys.extend(merged.map(|&at| {
            let (join, right) = (select.joins[at].kind, right(&select.joins[at]));
            Key { owner: owner.cloned(), placed, column: named.clone(), read: read.clone(), computed, join, right }
        }));
    }
    keys
}

/// The same fault (row `inner_using_key`): the keys of `keys` merged into the column of
/// `node`, a step of the lineage, the lineage's own for `root`: the outermost `SELECT`'s, at
/// the root, those of the CTE or the derived table that its step names, and those of a
/// branch or a subquery, which any step may merge; each with both its sides under `node`.
pub fn merged_at<'k>(node: &LineageNode, root: bool, keys: &'k [Key]) -> Vec<&'k Key> {
    let step = matches!(node.source_kind, SourceKind::Cte | SourceKind::DerivedTable);
    let owns = |key: &&Key| match &key.owner {
        _ if !key.placed => true,
        None => root,
        Some(owner) => step && owner.reported_as(&node.source_name),
    };
    // A key that the lineage gives one side of, as an outer join's, is that side's column.
    let both = |key: &&Key| node.downstream.iter().filter(|next| key.read.reported_as(&stands(next))).count() > 1;
    keys.iter().filter(owns).filter(|key| key.column.reported_as(&node.name)).filter(both).collect()
}

/// The same fault (row `inner_using_key`): the kinds of the left and the right sides of the
/// one key of `merged`, as [`merged_at`] gives them for `node`, with the key; none for no
/// key, and none at all where the lineage does not tell the sides, nor which step is the
/// merge of a key in a branch or a subquery.
pub fn sides_of<'k>(node: &LineageNode, merged: &[&'k Key]) -> Option<Option<((Kind, Kind), &'k Key)>> {
    let names = |key: &Key, right: &RelationName| {
        let sides = node.downstream.iter().filter(|next| key.read.reported_as(&stands(next)));
        sides.filter(|next| right.reported_as(&next.source_name)).count()
    };
    match merged {
        [] => Some(None),
        [key @ Key { placed: true, right: Some(right), .. }] if names(key, right) == 1 => {
            Some(Some((Kind::sides(key.join)?, *key)))
        }
        _ => None,
    }
}

/// The same fault (row `inner_using_key`): the kind of the steps' own expressions down to
/// a step whose own is `expression`, from `own`, theirs above it, by `sides`, as
/// [`sides_of`] gives them for the step: a merge's own expression holds its `COALESCE`,
/// which its sides' kinds replace; an expression around the key derives.
pub fn own_kind(sides: Option<((Kind, Kind), &Key)>, own: Kind, expression: &Expression) -> Kind {
    sides
        .map_or(own.max(Kind::expressed(expression)), |(_, key)| if key.computed { own.max(Kind::Derive) } else { own })
}

/// The same fault (row `inner_using_key`): the kind of the side of a merge, whose `sides`
/// [`sides_of`] gives, that `next`, a step under it, stands for, a merge's sides being the
/// steps that stand for its key: the right's where `next` is of the relation or the CTE
/// that the join joins; none where `next` stands for no side.
pub fn side_kind(sides: Option<((Kind, Kind), &Key)>, next: &LineageNode) -> Option<Kind> {
    let ((left, right), key) = sides.filter(|(_, key)| key.read.reported_as(&stands(next)))?;
    match &key.right {
        Some(joined) if joined.reported_as(&next.source_name) => Some(right),
        _ => Some(left),
    }
}

/// The column that `next`, a step of the lineage, stands for: a leaf's, or that of a CTE or
/// a derived table.
fn stands(next: &LineageNode) -> String {
    match &next.expression {
        Expression::Column(column) => column.name.name.clone(),
        _ => next.name.clone(),
    }
}

/// The faults of rows `inner_using_key` and `filtering_branch`, as [`listed_reads`] and
/// [`filtering_kind`] state them: the kind with which a projection's reference of `kind`
/// reaches the output column whose lineage [`lineages`] gives as `step`, from the steps
/// that `leaf` tells, those of the reference's parent. A path down to such a step gives the
/// last, in [`Kind`]'s order, of the reference's kind and the kinds of what it crosses:
/// rows through a filtering branch, as [`filtering_kind`] gives them, and the side of a
/// merge of `keys`, as [`merged_at`], [`sides_of`] and [`side_kind`] give it; the
/// reference's kind is `kind`, or, past a merge, that of the steps' own expressions, as
/// [`own_kind`] gives it. Where several paths reach such a step, the first of their kinds
/// in [`Kind`]'s order; `kind` where none does; none where the lineage does not tell a
/// merge's sides. It goes with the last of the two rows that a version of polyglot-sql
/// passes: the plan that removes that row's workarounds removes it, and `Reach::kind`,
/// which calls it, then gives `kind`.
pub fn lineage_kind(step: &LineageNode, keys: &[Key], kind: Kind, leaf: impl Fn(&LineageNode) -> bool) -> Option<Kind> {
    // Each step with the kind that its path gives, if any, the kind of the steps' own
    // expressions down to it, and whether the path crosses a merge.
    let mut pending = vec![(step, None, Kind::Copy, false, true)];
    let mut reached = Vec::new();
    while let Some((node, through, own, crossed, root)) = pending.pop() {
        let through = through.max(filtering_kind(node));
        let merged = merged_at(node, root, keys);
        let sides = sides_of(node, &merged)?;
        let own = own_kind(sides, own, &node.expression);
        if leaf(node) {
            let reference = if crossed { own } else { kind };
            reached.push(through.map_or(reference, |through| through.max(reference)));
        }
        pending.extend(node.downstream.iter().map(|next| {
            let side = side_kind(sides, next);
            (next, through.max(side), own, crossed || side.is_some(), false)
        }));
    }
    Some(reached.into_iter().min().unwrap_or(kind))
}

/// polyglot-sql gives a use in a subquery the context of its own clause and the path of its
/// scope, not the clause of the `SELECT` that holds the subquery, which decides the output
/// columns that the use reaches (row `holding_clause`): whether the scope at `path` among
/// `all` is, or is in, the branch that filters an `INTERSECT` or an `EXCEPT`, whose select
/// list decides rows.
pub fn in_filtering_branch(all: &[Scoped], path: &ScopePath) -> bool {
    let set = |parent: ScopePath, at| all.iter().any(|other| other.path == parent && filters(other.scope, at));
    path.steps().any(|(parent, kind, at)| kind == ScopeKind::Branch && set(parent, at))
}

/// The same fault (row `holding_clause`): each item of `select`'s list with its holder: the
/// output column at its index or, in the CTE or the derived table `owner`, the column that
/// the list names there; a set operation's filter where `filtering`, as
/// [`in_filtering_branch`] tells it; none after a `*`, where its index would count the `*`
/// as one.
pub fn listed_holders<'a>(
    select: &'a Select,
    owner: Option<&'a Name>,
    filtering: bool,
    sql: &'a Sql,
) -> impl Iterator<Item = (Option<Holder>, &'a Expression)> + 'a {
    let star = select.expressions.iter().position(|expression| matches!(expression, Expression::Star(_)));
    select.expressions.iter().enumerate().map(move |(at, expression)| {
        if filtering {
            return (Some(Holder::Clause(ColumnUseContext::SetOperationFilter)), expression);
        }
        let holder =
            owner.map_or(Some(Holder::Output(at)), |owner| Some(Holder::Column(owner.clone(), name(expression, sql)?)));
        (holder.filter(|_| star.is_none_or(|star| at < star)), expression)
    })
}

/// The same fault (row `holding_clause`): the clauses of `select` after its list, up to its
/// `GROUP BY`, each expression with its holder, in the order of polyglot-sql's
/// `collect_subqueries`: its joins' conditions, its `WHERE`, its `GROUP BY`'s keys. That
/// order falls in two at grouping: these are the clauses before aggregation, and
/// [`later_clause_holders`] gives those after it.
pub fn clause_holders(select: &Select) -> impl Iterator<Item = (Option<Holder>, &Expression)> {
    let clause = |context| Some(Holder::Clause(context));
    let ons = select.joins.iter().flat_map(|join| join.on.iter().chain(&join.match_condition));
    let groups = select.group_by.iter().flat_map(|group| &group.expressions);
    (ons.map(move |on| (clause(ColumnUseContext::Join), on)))
        .chain(select.where_clause.iter().map(move |filter| (clause(ColumnUseContext::Filter), &filter.this)))
        .chain(groups.map(move |key| (clause(ColumnUseContext::Group), key)))
}

/// The same fault (row `holding_clause`): the clauses of `select` after its `GROUP BY`, each
/// expression with its holder, in the order of polyglot-sql's `collect_subqueries`: its
/// `HAVING`, its `QUALIFY`, its `ORDER BY`'s keys. That order falls in two at grouping:
/// these are the clauses after aggregation, and [`clause_holders`] gives those before it.
pub fn later_clause_holders(select: &Select) -> impl Iterator<Item = (Option<Holder>, &Expression)> {
    let clause = |context| Some(Holder::Clause(context));
    let orders = select.order_by.iter().flat_map(|order| order.expressions.iter().map(|key| &key.this));
    (select.having.iter().map(move |having| (clause(ColumnUseContext::Having), &having.this)))
        .chain(select.qualify.iter().map(move |qualify| (clause(ColumnUseContext::Qualify), &qualify.this)))
        .chain(orders.map(move |key| (clause(ColumnUseContext::Order), key)))
}

/// The same fault (row `holding_clause`): each subquery that `clause` holds, once, with
/// `holder`, as polyglot-sql's `collect_subqueries` finds them by `walk_in_scope`: a
/// `Subquery` with no alias, the query of `EXISTS` and of `IN`, and that of `ANY` and `ALL`.
pub fn subqueries_held(holder: Option<Holder>, clause: &Expression) -> Vec<(Option<Holder>, &Expression)> {
    let mut seen = HashSet::new();
    let held = in_scope(clause).filter_map(|node| {
        let query = match node {
            Expression::Subquery(subquery) if subquery.alias.is_none() => &subquery.this,
            Expression::Exists(exists) => &exists.this,
            Expression::In(in_) => in_.query.as_ref()?,
            Expression::Any(quantified) | Expression::All(quantified) => &quantified.subquery,
            _ => return None,
        };
        Some((holder.clone(), query))
    });
    held.filter(|(_, query)| seen.insert(*query as *const Expression)).collect()
}

/// The same fault (row `holding_clause`): each subquery of the scope at `path` among `all`,
/// by its path, with its holder in `held`, the subqueries of that scope's `SELECT` in
/// polyglot-sql's order, as [`subqueries_held`] gives them; none for one that the engine
/// numbers otherwise.
pub fn holders_at(
    all: &[Scoped],
    path: &ScopePath,
    held: &[(Option<Holder>, &Expression)],
) -> Vec<(ScopePath, Option<Holder>)> {
    let found = all.iter().filter_map(|subquery| {
        let (_, _, at) = subquery.path.steps().next_back().filter(|_| subquery.path.holder().as_ref() == Some(path))?;
        let query = &subquery.scope.expression;
        let holder = held.get(at).and_then(|(holder, held)| holder.clone().filter(|_| *held == query));
        Some((subquery.path.clone(), holder))
    });
    found.collect()
}

/// polyglot-sql refuses a T-SQL declaration, a `CREATE TABLE` with no `AS` outside
/// parentheses, that holds a storage clause, though none bears on lineage (row
/// `tsql_storage_clauses`): in T-SQL, where `words` are such a declaration's, the place of the `)`
/// of its column list, its first parentheses; none otherwise.
pub fn declared_list(words: &Words, dialect: &dyn Grammar) -> Option<usize> {
    let first: Vec<TokenType> = words.tokens.iter().take(2).map(|token| token.token_type).collect();
    let declaration = dialect.polyglot() == DialectType::TSQL && first == [TokenType::Create, TokenType::Table];
    words.outside(&[")"]).filter(|_| declaration && words.outside(&["AS"]).is_none())
}

/// The same fault (row `tsql_storage_clauses`): `chars`, whose words are `words`, with `SPARSE` and
/// `FILESTREAM` after a column's first token, in the column list that ends at `list`, as
/// [`declared_list`] places it, as spaces.
pub fn without_sparse_or_filestream(chars: &mut [char], words: &Words, list: usize) {
    for at in 0..list {
        let attribute = words.depth(at) > 0 && ["SPARSE", "FILESTREAM"].contains(&words.word(at));
        if attribute && !["(", ","].contains(&words.word(at - 1)) {
            blank(chars, covered(&words.tokens[at..at + 1]));
        }
    }
}

/// The same fault (row `tsql_storage_clauses`): `chars`, whose words are `words`, with every token
/// after the column list that ends at `list`, as [`declared_list`] places it, from its first
/// storage clause outside parentheses on, as spaces: `FILESTREAM_ON` with its filegroup, `WITH`
/// with its options, and `ON` before a bare word that polyglot-sql takes for a keyword, as
/// `PRIMARY` or `Date`, but not `ON` before a quoted name, an identifier or a partition scheme,
/// which polyglot-sql reads.
pub fn without_storage_clauses(chars: &mut [char], words: &Words, list: usize) {
    let mut blanked = false;
    for at in list + 1..words.tokens.len() {
        let keyword = words.word(at) == "ON"
            && !words.word(at + 1).is_empty()
            && words.tokens[at + 1].token_type != TokenType::Var;
        let storage = keyword || ["FILESTREAM_ON", "WITH"].contains(&words.word(at));
        blanked |= words.depth(at) == 0 && storage;
        if blanked {
            blank(chars, covered(&words.tokens[at..at + 1]));
        }
    }
}

/// polyglot-sql's references name no column of the steps that their paths cross, so that a
/// use in a subquery of a CTE's or a derived table's select list says nothing of the output
/// columns that read that column (row `reference_through_a_cte_column`): the indices, below
/// `outputs`, of the output columns whose lineage in `lineage`, as [`lineages`] gives it,
/// passes through `column` of `source`, that CTE or derived table; none where a lineage is
/// not given. The part `held` of the condition of `Reach::with_outputs` goes with it.
pub fn passing_through(
    lineage: &[Option<LineageNode>],
    outputs: usize,
    source: &Name,
    column: &Name,
) -> Option<Vec<usize>> {
    let passes = |index: usize| {
        let mut nodes = lineage.get(index)?.as_ref()?.walk();
        Some(nodes.any(|node| source.reported_as(&node.source_name) && column.reported_as(&node.name)).then_some(index))
    };
    let indices = (0..outputs).map(passes).collect::<Option<Vec<_>>>();
    indices.map(|indices| indices.into_iter().flatten().collect())
}

/// Whether the select list of `select` holds a `*`, qualified or not.
fn star_listed(select: &Select) -> bool {
    select.expressions.iter().any(|item| matches!(item, Expression::Star(_)))
}

/// Whether a `SELECT` of `query`, at any level, holds a `*` over a join that merges keys.
fn holds_merged_star(query: &Expression) -> bool {
    query
        .dfs()
        .filter_map(Expression::as_select)
        .any(|select| select.joins.iter().any(merges_keys) && star_listed(select))
}

/// The characters of `span` in `chars` as spaces, but its newlines, so that every place
/// stays.
fn blank(chars: &mut [char], span: Range<usize>) {
    chars[span].iter_mut().filter(|char| **char != '\n').for_each(|char| *char = ' ');
}

/// A gap, `analysis_failed`, with `detail`, for each expression of `query` that `found` finds.
fn failed(query: &Expression, found: impl Fn(&&Expression) -> bool, detail: &str) -> Vec<Gap> {
    query.dfs().filter(found).map(|_| Gap::of(GapReason::AnalysisFailed, None, detail)).collect()
}
