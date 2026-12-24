// SPDX-License-Identifier: EUPL-1.2
//! A script: a file of SQL statements, read in order as SQL Server's tools, Snowflake and
//! DuckDB write them, and what its reader finds in it.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use polyglot_sql::expressions::{CreateTable, ExecuteStatement, Expression, Literal, TableConstraint, Use};
use polyglot_sql::{Token, TokenType, parse_one};
use serde::Serialize;
use serde_json::{Value, json};

use crate::dialect::Dialect;
use crate::relation::{Defaults, Name, RelationName, listing, one_line};
use crate::workaround;
use crate::write::{Place, Words, Write, nesting, word};

/// The first words of T-SQL's statements, before which a window may end; not `WITH`, which
/// also starts a table hint.
const CUTS: &str = "ALTER BACKUP BEGIN BREAK BULK CHECKPOINT CLOSE COMMIT CONTINUE CREATE DBCC DEALLOCATE \
    DECLARE DELETE DENY DISABLE DROP ELSE ENABLE END EXEC EXECUTE FETCH GOTO GRANT IF INSERT KILL MERGE OPEN PRINT \
    RAISERROR READTEXT RECONFIGURE RESTORE RETURN REVERT REVOKE ROLLBACK SAVE SELECT SET SETUSER THROW TRUNCATE \
    UPDATE UPDATETEXT USE WAITFOR WHILE WRITETEXT";

/// What a T-SQL batch creates or alters when it is one statement: a view or a routine.
const ROUTINES: [TokenType; 4] = [TokenType::View, TokenType::Procedure, TokenType::Function, TokenType::Trigger];

/// Where a statement stands in its file: where the file's lines start, which its statements share;
/// the offset of its first character, or, for the statement that `sp_executesql` runs, that of the
/// `EXEC`; and, for such a statement, the offset of each of its characters, since the string that
/// holds it doubles its quotes.
#[derive(Clone)]
pub struct Position {
    starts: Arc<Vec<usize>>,
    first: usize,
    run: Option<Vec<usize>>,
}

impl Position {
    /// The place in the file of the statement: that of its first character, or of the `EXEC` that
    /// runs it.
    pub fn start(&self) -> Place {
        Place::at(&self.starts, self.first)
    }

    /// The place in the file of the character at `offset` in the statement.
    pub fn at(&self, offset: usize) -> Place {
        Place::at(&self.starts, self.run.as_ref().map_or_else(|| self.first + offset, |run| run[offset]))
    }

    /// The position of the statement that this one runs, whose characters are at `offsets` in it.
    pub fn run(&self, offsets: impl Iterator<Item = usize>) -> Position {
        Position { run: Some(offsets.map(|offset| self.at(offset).offset).collect()), ..self.clone() }
    }
}

/// A write found in a script, its id its place, that of its first token, in its file; and where
/// its statement stands there.
#[derive(Serialize)]
pub struct Scripted {
    #[serde(flatten)]
    pub write: Write,
    #[serde(skip)]
    pub position: Position,
}

/// What the reading of scripts finds besides their writes: a statement refused, a write or a
/// declaration, with polyglot's message or the catalog's rule that it breaks, text not read,
/// or a relation declared again, each with its place; once the writes are ordered, a cycle of
/// writes, with the relations that they write, or a relation replaced twice.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Finding {
    Refused {
        place: String,
        detail: String,
        #[serde(skip)]
        write: bool,
    },
    NotRead {
        place: String,
        detail: String,
    },
    DeclaredTwice {
        place: String,
        relation: RelationName,
    },
    Cycle {
        writes: Vec<String>,
        relations: Vec<RelationName>,
    },
    ReplacedTwice {
        relation: RelationName,
        writes: Vec<String>,
    },
}

impl fmt::Display for Finding {
    /// Its kind and a colon, then its place and its detail on one line, its place and its
    /// relation, its writes and their relations, or its relation and its writes.
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Finding::Refused { place, detail, .. } => write!(formatter, "refused: {place} {}", one_line(detail)),
            Finding::NotRead { place, detail } => write!(formatter, "not_read: {place} {}", one_line(detail)),
            Finding::DeclaredTwice { place, relation } => write!(formatter, "declared_twice: {place} {relation}"),
            Finding::Cycle { writes, relations } => {
                write!(formatter, "cycle: {} ({})", listing(writes), listing(relations))
            }
            Finding::ReplacedTwice { relation, writes } => {
                write!(formatter, "replaced_twice: {relation} ({})", listing(writes))
            }
        }
    }
}

/// The statements of scripts that are neither a write, a declaration nor a `USE`, and are not
/// told as findings: how many there are under each keyword, as [`Script::skip`] gives it, the
/// keywords in their byte order.
#[derive(Default)]
pub struct Skipped {
    counts: BTreeMap<String, usize>,
}

impl Skipped {
    /// Counts the statements of `other` too.
    pub fn add(&mut self, other: Skipped) {
        for (keyword, count) in other.counts {
            *self.counts.entry(keyword).or_default() += count;
        }
    }

    /// The fields that these statements give a command's JSON: `skipped`, their number, and
    /// `skipped_by`, each keyword with its count.
    pub fn fields(&self) -> [(&'static str, Value); 2] {
        let by = self.counts.iter().map(|(keyword, count)| json!({"keyword": keyword, "count": count}));
        [("skipped", json!(self.counts.values().sum::<usize>())), ("skipped_by", by.collect())]
    }

    /// The lines that these statements give a command's text: their number, with the count of
    /// each keyword, and, where `SELECT` or `WITH` is among them, a line on those queries without
    /// a target.
    pub fn lines(&self) -> Vec<String> {
        let listed = listing(self.counts.iter().map(|(keyword, count)| format!("{keyword} {count}")));
        let listed = (!listed.is_empty()).then_some(format!(" ({listed})")).unwrap_or_default();
        let skipped = format!("skipped: {}{listed}", self.counts.values().sum::<usize>());
        let queries: usize = ["SELECT", "WITH"].iter().filter_map(|keyword| self.counts.get(*keyword)).sum();
        let advice = format!("queries without a target: {queries}; create view <target> as <query> makes each a write");
        std::iter::once(skipped).chain((queries > 0).then_some(advice)).collect()
    }
}

/// A file read as a script: its writes, in reading order, its findings, but for those of
/// the catalog's rule, which [`Graph::of`](crate::graph::Graph::of) adds at their place,
/// and its statements skipped; its declarations whose names read, in order,
/// each with its place, its relation, its columns and the number of findings before it; the
/// targets of its replace writes that do not parse, where their names read; its path, and the
/// defaults as they stand.
pub struct Script {
    pub writes: Vec<Scripted>,
    pub findings: Vec<Finding>,
    pub skipped: Skipped,
    pub declarations: Vec<(String, RelationName, Vec<Name>, usize)>,
    pub untold: Vec<RelationName>,
    path: String,
    defaults: Defaults,
}

impl Script {
    /// The script that `bytes`, the file at `path`, hold under `dialect`, its names
    /// completed by `defaults` until a `USE` changes them, read against an empty catalog,
    /// since nothing that it keeps of a write depends on one. A byte order mark chooses UTF-8, UTF-16 LE or UTF-16 BE; none,
    /// UTF-8. The text, tokenized once, is split at each `;` at depth 0 and, in T-SQL, into
    /// batches at each line of `GO` and each SQLCMD line, a batch that creates or alters a
    /// view or a routine being one statement; the rest of T-SQL's into windows, each ending
    /// before the next cut and growing over it while its parse fails at its last token, or
    /// ending where polyglot-sql stops after a complete statement at a statement's first
    /// word; each parsed as [`parse`] reads it. A file that does not decode or tokenize is
    /// not read.
    pub fn read(path: &str, bytes: &[u8], dialect: Dialect, defaults: Defaults) -> Script {
        let mut script = Script {
            writes: Vec::new(),
            findings: Vec::new(),
            skipped: Skipped::default(),
            declarations: Vec::new(),
            untold: Vec::new(),
            path: path.to_string(),
            defaults,
        };
        // UTF-16 after its byte order mark, which gives its order; else UTF-8, after its own or none.
        let utf16 = |mark: [u8; 2], unit: fn([u8; 2]) -> u16| {
            let (pairs, rest) = bytes.strip_prefix(&mark)?.as_chunks::<2>();
            let text = char::decode_utf16(pairs.iter().map(|pair| unit(*pair))).collect::<Result<String, _>>();
            Some(text.ok().filter(|_| rest.is_empty()))
        };
        let utf8 = || String::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes).to_vec()).ok();
        let text = (utf16([0xFF, 0xFE], u16::from_le_bytes))
            .or_else(|| utf16([0xFE, 0xFF], u16::from_be_bytes))
            .unwrap_or_else(utf8);
        let text = text.ok_or_else(|| "not UTF-8, nor UTF-16 after a byte order mark".to_string());
        let tokenize = |text: String| Ok((dialect.tokens(&text).map_err(|error| error.to_string())?, text));
        let (tokens, text) = match text.and_then(tokenize) {
            Ok(read) => read,
            Err(detail) => {
                script.findings.push(Finding::NotRead { place: script.path.clone(), detail });
                return script;
            }
        };
        let mut chars: Vec<char> = text.chars().collect();
        workaround::uncommented(&mut chars, &tokens);
        let starts = Arc::new(Place::starts(&chars));
        let first = |at: usize| at == 0 || chars[tokens[at - 1].span.end..tokens[at].span.start].contains(&'\n');
        let tsql = dialect == Dialect::Tsql;
        // Whether `token` is one of T-SQL's first words of statements.
        let opens = |token: &Token| {
            tsql && word(token).is_some_and(|word| CUTS.split(' ').any(|cut| word.eq_ignore_ascii_case(cut)))
        };
        let breaks: Vec<usize> = (0..tokens.len()).filter(|&at| first(at)).chain([tokens.len()]).collect();
        let lines: Vec<Range<usize>> = breaks.windows(2).map(|pair| pair[0]..pair[1]).collect();
        // T-SQL's separators of batches, which no statement holds: a line of `GO`, any case,
        // with an optional count, and a SQLCMD line, whose first token is `:`.
        let separator = |line: &Range<usize>| {
            let go = |token: &Token| token.token_type == TokenType::Var && token.text.eq_ignore_ascii_case("go");
            tsql && match &tokens[line.clone()] {
                [colon, ..] if colon.token_type == TokenType::Colon => true,
                [word] => go(word),
                [word, count] => go(word) && count.token_type == TokenType::Number,
                _ => false,
            }
        };
        let batches = lines.split(separator).filter_map(|batch| {
            let batch = batch.first()?.start..batch.last()?.end;
            let kinds: Vec<TokenType> = tokens[batch.clone()].iter().take(4).map(|token| token.token_type).collect();
            let whole = tsql
                && matches!(kinds.as_slice(),
                    [TokenType::Create, TokenType::Or, TokenType::Alter, kind, ..]
                    | [TokenType::Create | TokenType::Alter, kind, ..] if ROUTINES.contains(kind));
            Some((batch, whole))
        });
        for (batch, whole) in batches {
            let mut depth = 0;
            // Where a statement of the batch may end: for good at a `;` at depth 0, which no
            // statement holds; before a cut, a token first on its line at depth 0 among
            // T-SQL's first words; neither in a batch that is one statement.
            let ends = batch.clone().filter_map(|at| {
                let token = &tokens[at];
                depth += nesting(token);
                let cut = first(at) && opens(token);
                let semicolon = token.token_type == TokenType::Semicolon;
                (!whole && depth == 0 && (semicolon || cut)).then_some((at, semicolon))
            });
            let ends: Vec<(usize, bool)> = ends.chain([(batch.end, true)]).collect();
            let (mut from, mut next) = (batch.start, 0);
            while from < batch.end {
                let (to, hard) = ends[next];
                next += 1;
                if to == from {
                    from += usize::from(hard);
                    continue;
                }
                let start = tokens[from].span.start;
                let window: String = chars[start..tokens[to - 1].span.end].iter().collect();
                let parsed = parse(&window, dialect);
                // At a statement's first word where polyglot-sql stops, as [`workaround::stop`]
                // finds it, even within a line, the window ends there.
                let cut = workaround::stop(&parsed, start, &tokens);
                let cut = cut.filter(|&cut| from < cut && cut < to && opens(&tokens[cut]));
                let position = Position { starts: Arc::clone(&starts), first: start, run: None };
                // polyglot's message, at the place in the file where it stops, not in the window.
                let detail = |error| match error {
                    polyglot_sql::Error::Parse { message, start: offset, .. } => {
                        format!("{message}, at {}", position.at(offset))
                    }
                    error => error.to_string(),
                };
                match (cut, parsed) {
                    (Some(cut), _) => {
                        let head: String = chars[start..tokens[cut - 1].span.end].iter().collect();
                        let parsed = parse(&head, dialect).map_err(detail);
                        script.statement(parsed, &head, position, dialect);
                        (from, next) = (cut, next - 1);
                    }
                    // A window that fails at its last token ran out of text: it grows.
                    (None, Err(error))
                        if !hard && error.start().is_some_and(|at| start + at >= tokens[to - 1].span.start) => {}
                    (None, parsed) => {
                        let parsed = parsed.map_err(detail);
                        script.statement(parsed, &window, position, dialect);
                        from = to + usize::from(hard);
                    }
                }
            }
        }
        script
    }

    /// Reads `parsed`, the parse of `text`, a statement of the script at `position`, as
    /// [`Script::parsed`] reads its tree. One that does not parse is refused, reported when its
    /// first words make it a write, the target that it replaces, if any, kept, or a declaration,
    /// a `CREATE TABLE` with no `AS`.
    fn statement(&mut self, parsed: Result<Expression, String>, text: &str, position: Position, dialect: Dialect) {
        let detail = match parsed {
            Ok(tree) => return self.parsed(tree, text, position, dialect),
            Err(error) => error,
        };
        let words = Words::read(text, dialect);
        let (kinds, write) = (words.kinds_outside(), Write::mode_by_words(&words).is_some());
        let head = kinds.split(|kind| *kind == TokenType::As).next().unwrap_or_default();
        if write || head.first() == Some(&TokenType::Create) && head.contains(&TokenType::Table) {
            let place = format!("{}:{}", self.path, position.start());
            self.findings.push(Finding::Refused { place, detail, write });
            let defaults = self.defaults.read(dialect).expect("the defaults read, as they did when given");
            self.untold.extend(Write::target_by_words(text, &words, dialect, &defaults));
        } else {
            self.skip(text, dialect);
        }
    }

    /// Counts `text`, a statement skipped, under its keyword under `dialect`: its first word
    /// past any `(`, in upper case, `-` where its first token is a quoted name or a string;
    /// after `CREATE`, `ALTER` or `DROP`, with the first word after it that is none of those
    /// passed over, as `CREATE INDEX` for `CREATE UNIQUE NONCLUSTERED INDEX`.
    fn skip(&mut self, text: &str, dialect: Dialect) {
        let words = Words::read(text, dialect);
        let count = words.tokens.len();
        let opened = (0..count).find(|&at| words.word(at) != "(").unwrap_or(count);
        let first = Some(words.word(opened)).filter(|word| !word.is_empty()).unwrap_or("-");
        let passed = ["OR", "REPLACE", "ALTER", "UNIQUE", "CLUSTERED", "NONCLUSTERED"];
        let next = (opened + 1..count).map(|at| words.word(at)).find(|word| !passed.contains(word));
        let keyword = match next {
            Some(next) if ["CREATE", "ALTER", "DROP"].contains(&first) => format!("{first} {next}"),
            _ => first.to_string(),
        };
        *self.skipped.counts.entry(keyword).or_default() += 1;
    }

    /// Reads `tree`, the tree of `text`, a statement of the script at `position`: a write; a
    /// declaration, as [`Script::declared`] reads it; a `USE`, as [`Script::used`] does; dynamic
    /// SQL, `EXEC` of a string, a variable or `sp_executesql`, not read but for the statement that
    /// [`Script::run`] finds; any other statement, skipped.
    fn parsed(&mut self, tree: Expression, text: &str, position: Position, dialect: Dialect) {
        let id = format!("{}:{}", self.path, position.start());
        let defaults = self.defaults.read(dialect).expect("the defaults read, as they did when given");
        if let Ok(write) = Write::of(id.clone(), (&tree, text), None, dialect, defaults.clone()) {
            self.writes.push(Scripted { write, position });
            return;
        }
        match &tree {
            // A `USE` that dynamic SQL runs holds for that SQL alone.
            Expression::Use(used) if position.run.is_none() => match self.used(used, text, dialect) {
                Some(defaults) => self.defaults = defaults,
                None => self.skip(text, dialect),
            },
            Expression::Execute(execute) if Script::dynamic(execute, text, dialect) => {
                match Script::run(execute, text, dialect).filter(|_| position.run.is_none()) {
                    Some((tree, text, offsets)) => {
                        self.parsed(tree, &text, position.run(offsets.into_iter()), dialect);
                    }
                    None => self.findings.push(Finding::NotRead { place: id, detail: "dynamic SQL".to_string() }),
                }
            }
            Expression::CreateTable(create) if Script::declares(create) => {
                match Script::declared(create, text, dialect, &defaults) {
                    Some((relation, columns)) => self.declarations.push((id, relation, columns, self.findings.len())),
                    None => {
                        let detail = "a name that it declares does not read".to_string();
                        self.findings.push(Finding::Refused { place: id, detail, write: false })
                    }
                }
            }
            _ => self.skip(text, dialect),
        }
    }

    /// The defaults after `used`, the `USE` that `text` is: the parts of its name are what follows
    /// `USE` and the word of its kind, whatever that word. None where it sets no default.
    pub fn used(&self, used: &Use, text: &str, dialect: Dialect) -> Option<Defaults> {
        let (words, sql) = (Words::read(text, dialect), text.chars().collect::<Vec<_>>());
        let named = words.tokens.iter().skip(1 + usize::from(used.kind.is_some()));
        let named = named.filter(|token| token.token_type != TokenType::Dot);
        let parts: Vec<String> = named.map(|token| sql[token.span.start..token.span.end].iter().collect()).collect();
        self.defaults.used(used.kind, &parts, dialect)
    }

    /// Whether `execute`, the `EXEC` that `text` is, runs dynamic SQL: a string, a variable, or
    /// `sp_executesql`, bare or under `dbo`, which SSMS's existence check calls.
    pub fn dynamic(execute: &ExecuteStatement, text: &str, dialect: Dialect) -> bool {
        let dbo: Vec<Name> = Name::read("dbo", dialect).into_iter().collect();
        let sql: Vec<char> = text.chars().collect();
        match &execute.this {
            Expression::Paren(_) => true,
            Expression::Table(table) => {
                let executesql = RelationName::read("dbo.sp_executesql", dialect, &dbo).ok();
                RelationName::of(table, &sql, dialect, &dbo) == executesql
            }
            _ => false,
        }
    }

    /// The statement that `execute`, the `EXEC` that `text` is, runs, as SSMS's existence check
    /// writes it: the national string given as `@statement`, where it parses; with its text, and
    /// the offset in `text` of each of its characters, between the string's quotes, each doubled
    /// quote once.
    pub fn run(execute: &ExecuteStatement, text: &str, dialect: Dialect) -> Option<(Expression, String, Vec<usize>)> {
        let given = execute.parameters.iter().find(|parameter| parameter.name.eq_ignore_ascii_case("@statement"))?;
        let Expression::Literal(literal) = &given.value else { return None };
        let Literal::NationalString(statement) = literal.as_ref() else { return None };
        let words = Words::read(text, dialect);
        let mut string = words.tokens.iter().skip_while(|token| !token.text.eq_ignore_ascii_case("@statement"));
        let string = string.find(|token| token.token_type == TokenType::NationalString)?;
        // Past `N'`, and past each doubled quote's first.
        let offsets = statement.chars().scan(string.span.start + 2, |next, char| {
            let offset = *next;
            *next += 1 + usize::from(char == '\'');
            Some(offset)
        });
        Some((parse(statement, dialect).ok()?, statement.clone(), offsets.collect()))
    }

    /// Whether `create`, a `CREATE TABLE` without a query, gives its relation a list of columns, as
    /// `LIKE` and `CLONE` do not.
    pub fn declares(create: &CreateTable) -> bool {
        let like = |constraint: &TableConstraint| matches!(constraint, TableConstraint::Like { .. });
        create.clone_source.is_none() && !create.constraints.iter().any(like)
    }

    /// The relation that `create`, the `CREATE TABLE` that `text` is, declares under `defaults`, and
    /// its columns; none where one of their names does not read.
    pub fn declared(
        create: &CreateTable,
        text: &str,
        dialect: Dialect,
        defaults: &[Name],
    ) -> Option<(RelationName, Vec<Name>)> {
        let sql: Vec<char> = text.chars().collect();
        let columns = create.columns.iter().map(|column| Name::of(&column.name, &sql, dialect)).collect();
        RelationName::of(&create.name, &sql, dialect, defaults).zip(columns)
    }
}

/// The parse of `text`, a statement, under `dialect`, read as [`workaround::unparenthesized`]
/// and [`workaround::without_grants_and_tags`] read it, and, in a T-SQL declaration that
/// [`workaround::declared_list`] finds, as [`workaround::without_sparse_or_filestream`] and
/// [`workaround::without_storage_clauses`] read it. Words in strings and quoted names are no
/// clauses' words; comments, newlines and every place are kept.
fn parse(text: &str, dialect: Dialect) -> Result<Expression, polyglot_sql::Error> {
    let (words, mut chars) = (Words::read(text, dialect), text.chars().collect::<Vec<char>>());
    workaround::unparenthesized(&mut chars, &words);
    workaround::without_grants_and_tags(&mut chars, &words, dialect);
    if let Some(list) = workaround::declared_list(&words, dialect) {
        workaround::without_sparse_or_filestream(&mut chars, &words, list);
        workaround::without_storage_clauses(&mut chars, &words, list);
    }
    parse_one(&chars.into_iter().collect::<String>(), dialect.polyglot())
}
