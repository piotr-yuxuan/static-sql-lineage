// SPDX-License-Identifier: EUPL-1.2
//! Every workaround of the faults of polyglot-sql's parser (R26), a function each, naming its faults,
//! their issues if any and their rows of `tests/engine.rs`, whose reasons name it back; no
//! other module holds one. Each changes nothing where its faults do not occur and keeps every
//! place; where it cannot be exact, the answer keeps a gap, or the engine's refusal.

use std::ops::Range;

use polyglot_sql::expressions::{Expression, Identifier, Join, JoinKind, Literal, ParameterStyle};
use polyglot_sql::expressions::{TableRef, ViewColumn};
use polyglot_sql::{DialectType, Error, Token, TokenType};

use crate::engine::grammar::{Grammar, literal};
use crate::engine::query::{Operation, Queries};
use crate::engine::sql::Sql;
use crate::engine::words::{COMPARED, QUERIES, SETS, Words, covered, first_at, nesting};
use crate::shared::name::Name;

/// The words that a parenthesized branch of a set operation holds none of outside its own
/// parentheses, for it to mean the same without them: a set operation's, the first four, as
/// [`SETS`] gives them, then those of a query's own order and limit.
const HELD: [&str; 9] = [SETS[0], SETS[1], SETS[2], SETS[3], "ORDER", "LIMIT", "OFFSET", "FETCH", "TOP"];

/// What a text of SQL never holds, after the text of a name that polyglot-sql would take for a word.
const MARK: char = '\0';

/// The names that polyglot-sql reads as functions without parentheses, or as what makes a list or an array.
const WORDS: [&str; 24] = [
    "current_date",
    "current_time",
    "current_timestamp",
    "current_datetime",
    "current_user",
    "current_role",
    "current_schema",
    "current_catalog",
    "localtime",
    "localtimestamp",
    "systimestamp",
    "getdate",
    "sysdate",
    "sysdatetime",
    "now",
    "utc_date",
    "utc_time",
    "utc_timestamp",
    "session_user",
    "system_user",
    "pi",
    "curdate",
    "list",
    "array",
];

/// Every comment of `chars`, whose tokens are `tokens`, as spaces by [`blank`]: the
/// characters between tokens and after the last, a text of no token left as it is, and
/// each `Hint` token, which polyglot-sql makes of every `/*+ ... */`. No comment bears on
/// lineage, and a fault goes, in every dialect: a `/*+ ... */` in an expression or after
/// a column refused, "Unexpected token: Hint" (row `hint_in_an_expression`).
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
fn given(text: &str, dialect: &dyn Grammar) -> (Words, Vec<char>) {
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
/// branch as spaces. A fault goes, in every dialect: polyglot-sql takes a first branch after a
/// view's `AS` for the view's whole query, and refuses the statement (row
/// `parenthesized_first_branch`). A branch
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

/// The tree under `dialect` of `text`, a statement, as [`given`] reads it, and, for a T-SQL declaration that
/// [`declared_list`] finds, as [`without_sparse_or_filestream`] and [`without_storage_clauses`] do, then as [`paired`]
/// has it read. Words in strings and quoted names are no clauses' words; comments, newlines and every place are kept.
pub fn parsed(text: &str, dialect: &dyn Grammar) -> Result<Expression, polyglot_sql::Error> {
    let (words, mut chars) = given(text, dialect);
    if let Some(list) = declared_list(&words, dialect) {
        without_sparse_or_filestream(&mut chars, &words, list);
        without_storage_clauses(&mut chars, &words, list);
    }
    let text = String::from_iter(chars);
    let tokens = paired(&text, &words, dialect);
    tokens.map_or_else(|| dialect.parse(&text), |tokens| dialect.parse_tokens(tokens, &text))
}

/// The tokens under `dialect` of `text`, a statement whose words are `words`, those of its grants and tags among them,
/// with each query that [`operands`] and [`arrays`] find in two more pairs of parentheses, which change nothing of its
/// meaning, and each name that [`mistaken`] finds with a [`MARK`]; none where they find none. Each added token stands
/// at the place of the one beside it, so that every place is that of `text`, by which a name is read.
fn paired(text: &str, words: &Words, dialect: &dyn Grammar) -> Option<Vec<Token>> {
    let found = operands(words).chain(arrays(words)).flatten().chain(mistaken(words, dialect)).next();
    found?;
    let mut words = Words::read(text, dialect);
    for at in mistaken(&words, dialect).collect::<Vec<_>>() {
        let named = &mut words.tokens[at];
        named.text.push(MARK);
        if named.token_type != TokenType::QuotedIdentifier {
            named.token_type = TokenType::Var;
        }
    }
    let places: Vec<usize> =
        operands(&words).chain(arrays(&words)).flatten().map(|at| words.tokens[at].span.start).collect();
    let times = |place| if places.contains(&place) { 3 } else { 1 };
    let tokens = words.tokens.iter().flat_map(|token| std::iter::repeat_n(token.clone(), times(token.span.start)));
    Some(tokens.collect())
}

/// polyglot-sql takes `MINUS` for the word of a set operation in every dialect (row `minus_is_a_name`): each one of
/// `tokens` as a name, where `minus`, the dialect's own word for `EXCEPT`, is none.
pub fn minus_as_a_name(tokens: &mut [Token], minus: Option<&str>) {
    let mistaken = |token: &&mut Token| {
        minus.is_none() && token.token_type == TokenType::Except && token.text.eq_ignore_ascii_case("minus")
    };
    tokens.iter_mut().filter(mistaken).for_each(|token| token.token_type = TokenType::Var);
}

/// The trees that `parse`, polyglot-sql's parser, makes of `tokens`, a text under `dialect`. Where they end within the
/// condition of a T-SQL `IF (...)`, or right after it, the parser that comes to this `IF` reads past the last token, and
/// panics (row `tsql_if_without_a_statement`): it is given the `)` that lack and a `;` after them, and the text is
/// refused at this `IF`, for which a statement must follow, unless the parser refuses it before its end, as it stops
/// at an `IF` after a complete statement.
pub fn with_ended_if(
    mut tokens: Vec<Token>,
    dialect: DialectType,
    parse: impl FnOnce(Vec<Token>) -> Result<Vec<Expression>, Error>,
) -> Result<Vec<Expression>, Error> {
    let unended = |at: &usize| {
        let mut depth = 0;
        let mut condition = tokens[at + 1..tokens.len() - 1].iter();
        [tokens[*at].token_type, tokens[at + 1].token_type] == [TokenType::If, TokenType::LParen]
            && condition.all(|token| {
                depth += nesting(token);
                depth > 0
            })
    };
    let found = (0..tokens.len().saturating_sub(1)).find(unended).filter(|_| dialect == DialectType::TSQL);
    let Some(at) = found else { return parse(tokens) };
    let (opening, mut after) = (tokens[at].span, tokens[tokens.len() - 1].span);
    after.start = after.end;
    let lacking: i32 = tokens[at + 1..].iter().map(nesting).sum();
    let added = (0..lacking).map(|_| (TokenType::RParen, ")")).chain([(TokenType::Semicolon, ";")]);
    tokens.extend(added.map(|(kind, text)| Token::new(kind, text, after)));
    let refused = parse(tokens).err().filter(|error| error.start().is_some_and(|start| start < after.start));
    let error = "Expected a statement after IF's condition";
    Err(refused.unwrap_or(Error::parse(error, opening.line, opening.column, opening.start, opening.end)))
}

/// The names of `words`, a text under `dialect`, that polyglot-sql takes for a word of the language, by its text
/// alone: a quoted one of [`WORDS`], but where it calls a function; and before a `[`, `list`, and `array` with one
/// index where the dialect makes no array so (row `name_that_is_a_word`).
fn mistaken(words: &Words, dialect: &dyn Grammar) -> impl Iterator<Item = usize> {
    (0..words.tokens.len()).filter(move |&at| {
        let Token { text, token_type, .. } = &words.tokens[at];
        match (*token_type == TokenType::QuotedIdentifier, words.word(at + 1), words.word(at)) {
            (true, next, _) => next != "(" && WORDS.iter().any(|word| text.eq_ignore_ascii_case(word)),
            (false, "[", "ARRAY") => !dialect.makes_arrays() && words.word(at + 3) == "]",
            (false, next, word) => (word, next) == ("LIST", "["),
        }
    })
}

/// The `(` and the `)` of each query in parentheses of `words` that ends an expression or a join right
/// before the words of a set operation, as in `where x = (select ...) union ...`: polyglot-sql takes
/// the operation for that query's own, and the branch after it goes, in every dialect (row
/// `set_operation_after_a_subquery`), unless three pairs of parentheses hold the query. It ends one
/// after `FROM`, but that of `IS DISTINCT FROM`, `IN` or `EXISTS` with its `)`. DuckDB's query may
/// begin with its `FROM`, as the operand of `TRIM (FROM ...)`, which is no query, does.
fn operands(words: &Words) -> impl Iterator<Item = [usize; 2]> {
    let query = |at: &usize| words.word(*at) == "(" && QUERIES.contains(&words.inside(*at));
    (0..words.tokens.len()).filter(query).filter_map(|open| {
        let close = words.closing(open)?;
        let ended = ["FROM", "IN", "EXISTS", "TRIM"].contains(&words.before(0, open));
        let ended = ended && !words.follow(open.saturating_sub(2), &COMPARED);
        let taken = HELD[..4].contains(&words.word(close + 1)) && !ended && !branch(words, open, close);
        taken.then_some([open, close])
    })
}

/// The `(` and the `)` of each `ARRAY (...)` of `words` that holds a query, which polyglot-sql refuses, in
/// every dialect, where it begins with its `WITH` or its `FROM` (row `query_of_an_array`), unless more
/// pairs of parentheses hold it. It reads
/// one that is in parentheses under a limit of its own, as in `array((select ...) limit 1)`, and
/// refuses it in more pairs, as it does the query that an `INSERT` or a `CREATE TABLE`, perhaps `IF
/// NOT EXISTS`, writes to a table named `array`.
fn arrays(words: &Words) -> impl Iterator<Item = [usize; 2]> {
    let array = |open: &usize| words.word(*open) == "(" && words.before(0, *open) == "ARRAY";
    const NAMED: [&str; 6] = ["INSERT", "INTO", "OVERWRITE", "TABLE", "EXISTS", "."];
    let value = |open: &usize| !NAMED.contains(&words.before(0, open - 1));
    let query = |open: &usize| QUERIES.contains(&words.inside(*open));
    (0..words.tokens.len()).filter(array).filter(value).filter(query).filter_map(|open| {
        let limited = words.word(open + 1) == "(" && HELD[4..].contains(&words.word(words.closing(open + 1)? + 1));
        (!limited).then_some([open, words.closing(open)?])
    })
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

/// The name of `identifier`, parsed from `sql`, by its text alone where polyglot-sql keeps no place of it, as that
/// of the alias of a `VALUES` without parentheses (row `alias_of_values_without_parentheses`), or where the
/// statement leaves the name unsaid.
pub fn unplaced_name(identifier: &Identifier, sql: &Sql) -> Option<Name> {
    sql.name(identifier).or_else(|| sql.dialect.name_kept(&identifier.name, identifier.quoted))
}

/// The parts of the name that `identifier`, parsed from `sql`, is, where polyglot-sql keeps those of a qualified
/// one as one text, as `p.s` in `p.s.*` (row `qualified_star`) and `s.k` in `* EXCLUDE (s.k)` (row
/// `qualified_name_that_a_star_leaves_out`); none for one that the parser made.
pub fn qualified(identifier: &Identifier, sql: &Sql) -> Vec<Name> {
    let written = identifier.span.and_then(|span| sql.chars.get(span.start..span.end));
    let written: String = written.into_iter().flatten().collect();
    let qualified = identifier.name.contains('.');
    let named = qualified.then(|| sql.dialect.relation_spelled(&written, &[]).ok()).flatten();
    named.map_or_else(|| sql.name(identifier).into_iter().collect(), |name| name.parts().to_vec())
}

/// `identifier` as `spelling`, that of its name in its text, writes it: quoted, though polyglot-sql keeps no quotes
/// of the name of a window (row `quoted_window_name`); and without the [`MARK`] that [`paired`] gives it.
pub fn written(identifier: &Identifier, spelling: &str) -> Identifier {
    let quoted = identifier.quoted || spelling.starts_with(['"', '`', '[']);
    Identifier { name: identifier.name.trim_end_matches(MARK).to_string(), quoted, ..identifier.clone() }
}

/// The names that an expression holds as words, each its parts, or none where it is no name; and the other
/// expressions that it holds.
pub type Worded<'e> = (Vec<Option<Vec<Name>>>, Vec<&'e Expression>);

/// The name that polyglot-sql keeps as a word, with the other expressions that `node` holds, where it is what
/// `CONNECT_BY_ROOT` reads (row `name_after_connect_by_root`), or the key of an aggregate that makes an object
/// (row `key_of_a_json_aggregate`); none elsewhere.
pub fn worded<'e>(node: &'e Expression, sql: &Sql) -> Option<Worded<'e>> {
    let (word, others) = match node {
        Expression::ConnectByRoot(root) => (&root.this, Vec::new()),
        Expression::JSONKeyValue(pair) => (&*pair.this, vec![&*pair.expression]),
        _ => return None,
    };
    let Expression::Var(word) = word else { return None };
    Some((vec![sql.parts_spelled(&word.this)], others))
}

/// The name of what Redshift's `@` takes the absolute value of, which polyglot-sql reads as a variable (row
/// `redshift_absolute_value`), as [`worded`] gives it; none elsewhere.
pub fn absolute<'e>(node: &'e Expression, sql: &Sql) -> Option<Worded<'e>> {
    let Expression::Parameter(value) = node else { return None };
    let taken = sql.dialect.takes_absolute() && value.style == ParameterStyle::At;
    Some((vec![sql.parts_spelled(value.name.as_deref().filter(|_| taken)?)], Vec::new()))
}

/// The names that polyglot-sql keeps apart in a path into a value of PostgreSQL's, as [`worded`] gives them: the
/// end of a slice, which it reads as a path into the value of its start (row
/// `postgresql_slice_between_columns`); and what stands before an arrow in the arguments of a function, which it
/// reads as the parameter of a lambda, though the dialect has none (row `postgresql_arrow_in_a_function`); none
/// elsewhere.
pub fn arrowed<'e>(node: &'e Expression, sql: &Sql) -> Option<Worded<'e>> {
    match node {
        Expression::Subscript(slice) if sql.dialect.slices() => {
            let Expression::JSONExtract(path) = &slice.index else { return None };
            Some((vec![sql.parts_spelled(literal(&path.expression)?)], vec![&slice.this, &*path.this]))
        }
        Expression::Lambda(arrow) if !sql.dialect.takes_lambdas() => {
            let read = arrow.parameters.iter().map(|value| Some(vec![sql.name(value)?]));
            Some((read.collect(), vec![&arrow.body]))
        }
        _ => None,
    }
}

/// The names of the columns that index a path into a value of Snowflake's, as `a:x[b]`, which polyglot-sql keeps
/// in the text of the path (row `snowflake_index_in_a_path`), as [`worded`] gives them; none elsewhere.
pub fn indexed<'e>(node: &'e Expression, sql: &Sql) -> Option<Worded<'e>> {
    let Expression::JSONExtract(path) = node else { return None };
    path.variant_extract.as_ref()?;
    let held = literal(&path.expression)?.split('[').skip(1).filter_map(|held| held.split(']').next());
    let words = held.filter(|held| held.starts_with(|first: char| first.is_alphabetic() || first == '_'));
    Some((words.map(|word| sql.parts_spelled(word)).collect(), vec![&*path.this]))
}

/// The text of `node`, the path into a value that Redshift's `FROM` walks into with the name of an index, as
/// `o.items AS f AT i`, which polyglot-sql reads as a column of one name (row
/// `redshift_navigation_with_an_index`); none for any other expression.
pub fn path_in_one_name(node: &Expression) -> Option<&str> {
    let Expression::Column(column) = node else { return None };
    (column.name.span.is_none() && column.name.name.contains('.')).then_some(&column.name.name)
}

/// The value that `node` walks into, and the names of its value and of its attribute, where it is
/// Redshift's `UNPIVOT o.a AS v AT z`, whose two names polyglot-sql keeps as one (row
/// `redshift_super_unpivot`); none for any other expression, and in any other dialect.
pub fn walked<'e>(node: &'e Expression, dialect: &dyn Grammar) -> Option<(&'e Expression, Vec<&'e str>)> {
    let Expression::Pivot(walk) = node else { return None };
    let names = walk.alias.iter().flat_map(|alias| alias.name.split(" AT ")).collect();
    (walk.unpivot && dialect.navigates()).then_some((&walk.this, names))
}

/// The relation that DuckDB's statement `PIVOT s ON ...` names, `input`, which polyglot-sql reads as a
/// column (row `duckdb_pivot_statement_reads_a_relation`); none for any other expression.
pub fn pivoted(input: &Expression) -> Option<TableRef> {
    let Expression::Column(column) = input else { return None };
    Some(TableRef { schema: column.table.clone(), ..TableRef::from_identifier(column.name.clone()) })
}

/// What `join` joins, and the pivots and unpivots after it, where they read the whole join, as `whole` says that
/// they do in the dialect: where the join has no condition, polyglot-sql gives them what it joins alone to read
/// (row `a_pivot_after_a_cross_join_reads_the_join`). A comma binds looser than they do.
pub fn joined_and_pivots(join: &Join, whole: bool) -> (&Expression, Vec<&Expression>) {
    let (mut joined, mut pivots) = (&join.this, Vec::new());
    let alone = join.on.is_none() && join.using.is_empty() && join.kind != JoinKind::Implicit;
    while let Some(input) = Queries::pivoted(joined).filter(|_| whole && alone) {
        pivots.push(joined);
        joined = input;
    }
    pivots.reverse();
    (joined, pivots.into_iter().chain(&join.pivots).collect())
}

/// T-SQL's alias written as a national string before its expression, `N'<name>' = <expression>` in a
/// select list, which SQL Server reads as an alias of the string's text, a form that its documentation
/// lists among deprecated features, and which polyglot-sql reads as a comparison (row
/// `tsql_national_string_alias_before_its_expression`): the name and the expression of `item`, an item of
/// a select list, where it is one; none elsewhere, and in any other dialect.
pub fn string_aliased<'t>(item: &'t Expression, dialect: &dyn Grammar) -> Option<(Option<Name>, &'t Expression)> {
    let Expression::Eq(comparison) = item else { return None };
    let Expression::Literal(literal) = &comparison.left else { return None };
    let Literal::NationalString(text) = literal.as_ref() else { return None };
    (dialect.polyglot() == DialectType::TSQL).then(|| (dialect.name_quoted(text), &comparison.right))
}

/// `name`, that of a function, whose parts polyglot-sql keeps as one text without their quotes nor their
/// places (row `function_name_parts`), as the tokens of `sql` write it before a `(`: the last time before
/// `alias`, the offset of the alias of its call, or the first time without one; `name` itself where none do.
pub fn name_written(name: &str, sql: &Sql, alias: Option<usize>) -> String {
    let (called, width) = (format!("{}(", name.to_lowercase()), 2 * name.split('.').count());
    let tokens = sql.dialect.tokens(sql.text).unwrap_or_default();
    let mut runs = tokens.windows(width).filter(|run| {
        let spelled: String = run.iter().map(|token| token.text.to_lowercase()).collect();
        alias.is_none_or(|alias| run[width - 1].span.end <= alias) && spelled == called
    });
    let run = if alias.is_some() { runs.next_back() } else { runs.next() };
    run.map_or(name.to_string(), |run| sql.chars[run[0].span.start..run[width - 2].span.end].iter().collect())
}

/// The offset of the word that opens a step, a derived table, a subquery or a branch, whose first name is at `offset`
/// in the text of `words`: its `SELECT`, or the `FROM` with which DuckDB's may begin, since polyglot-sql's tree of a
/// query has no place (row `step_place`). It is the first of the two in the text that holds the name, as
/// [`Words::start`] says where it begins, else in the one that holds that text, and so on: a `FROM` alone opens a query
/// where the text begins with it, with a `WITH`, or with the `INSERT` or the `CREATE` that the query is for, but for
/// `TRIM (FROM ...)`, which holds none.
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

/// The offset of the `VALUES` that opens a list, the last before `offset`, that of its name or of the first
/// name in it, in the text of `words`: polyglot-sql's tree keeps no place of it (row `values_step_place`).
pub fn unplaced_values(words: &Words, offset: usize) -> Option<usize> {
    let mut before = words.tokens[..words.at(offset)].iter().rev();
    before.find(|token| token.token_type == TokenType::Values).map(|token| token.span.start)
}

/// polyglot-sql's message for the token after a complete statement, once its parse is done:
/// `Parser::parse` raises it there alone.
const BOUNDARY: &str = "Invalid expression / Unexpected token";

/// The token of `tokens` at which polyglot-sql stops after a complete statement, by its
/// message, [`BOUNDARY`], in `parsed`, the parse of a window that starts at `start`: T-SQL ends
/// a statement with `;` or none, where polyglot-sql parses one statement only when `;` or the
/// end of the text follows it (row `tsql_statement_without_semicolon`). It relies on 0.14.12's
/// wording of that message.
pub fn stop(parsed: &Result<Expression, polyglot_sql::Error>, start: usize, tokens: &[Token]) -> Option<usize> {
    let Err(polyglot_sql::Error::Parse { message, start: at, .. }) = parsed else { return None };
    (message == BOUNDARY).then(|| first_at(tokens, start + at))
}

/// polyglot-sql gives a branch that begins with `FROM` each set operation after it (row
/// `from_first_branch_takes_what_follows`): whether the second branch of `operation`, in no parentheses, is
/// so another one, and pairs its columns, or keeps its rows, otherwise than `operation` does. Where both are
/// alike, their groups change nothing.
pub fn overreaching(operation: &Operation) -> bool {
    let [_, second] = operation.branches;
    let unlike =
        |next: Operation| operation.filters || operation.compares != next.compares || operation.by_name != next.by_name;
    matches!(second, Expression::Union(_) | Expression::Except(_)) && Operation::of(second).is_some_and(unlike)
}

/// polyglot-sql gives an `INTERSECT` all that stands before it for its first branch, though it takes its branches
/// before any other set operation does (row `intersect_takes_its_branches_first`): the query whose rows `operation`
/// compares with those of its second branch: for an `INTERSECT` after another set operation, in no parentheses, the
/// second branch of this one, else its first one. The columns that it gives are the same.
pub fn compared<'t>(operation: &Operation<'t>) -> &'t Expression {
    let [first, _] = operation.branches;
    let mut before = first;
    while let Expression::Intersect(set) = before {
        before = &set.left;
    }
    match Operation::of(before) {
        Some(before) if operation.compares == Some("INTERSECT") => before.branches[1],
        _ => first,
    }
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

/// polyglot-sql refuses a T-SQL declaration, a `CREATE TABLE` with no `AS` outside
/// parentheses, that holds a storage clause, though none bears on lineage (row
/// `tsql_storage_clauses`): in T-SQL, where `words` are such a declaration's, the place of the `)`
/// of its column list, its first parentheses; none otherwise.
fn declared_list(words: &Words, dialect: &dyn Grammar) -> Option<usize> {
    let first: Vec<TokenType> = words.tokens.iter().take(2).map(|token| token.token_type).collect();
    let declaration = dialect.polyglot() == DialectType::TSQL && first == [TokenType::Create, TokenType::Table];
    words.outside(&[")"]).filter(|_| declaration && words.outside(&["AS"]).is_none())
}

/// The same fault (row `tsql_storage_clauses`): `chars`, whose words are `words`, with `SPARSE` and
/// `FILESTREAM` after a column's first token, in the column list that ends at `list`, as
/// [`declared_list`] places it, as spaces.
fn without_sparse_or_filestream(chars: &mut [char], words: &Words, list: usize) {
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
fn without_storage_clauses(chars: &mut [char], words: &Words, list: usize) {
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

/// The characters of `span` in `chars` as spaces, but its newlines, so that every place
/// stays.
fn blank(chars: &mut [char], span: Range<usize>) {
    chars[span].iter_mut().filter(|char| **char != '\n').for_each(|char| *char = ' ');
}
