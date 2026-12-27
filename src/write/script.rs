// SPDX-License-Identifier: EUPL-1.2
//! A script: a file of SQL statements, read in order as SQL Server's tools, Snowflake and
//! DuckDB write them, and what its reader finds in it.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use polyglot_sql::expressions::{CreateTable, ExecuteStatement, Expression, Literal, TableConstraint, Use};
use polyglot_sql::{Token, TokenType};
use serde::Serialize;
use serde_json::{Value, json};

use crate::engine::grammar::Grammar;
use crate::engine::sql::Sql;
use crate::engine::words::{QUERIES, Words, covered, nesting, word};
use crate::engine::workaround;
use crate::shared::name::{Name, RelationName};
use crate::shared::text::listing;
use crate::write::{Place, Reading, Write};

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

    /// The message of `error`, on which the parse of the statement stops, with the place in the
    /// file where it does, where polyglot-sql gives one.
    pub fn stopped(&self, error: polyglot_sql::Error) -> String {
        match error {
            polyglot_sql::Error::Parse { message, start, .. } => format!("{message}, at {}", self.at(start)),
            error => error.to_string(),
        }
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
    Refused { place: String, detail: String },
    NotRead { place: String, detail: String },
    DeclaredTwice { place: String, relation: RelationName },
    Cycle { writes: Vec<String>, relations: Vec<RelationName> },
    ReplacedTwice { relation: RelationName, writes: Vec<String> },
}

impl Finding {
    /// That what `tree`, a write whose place is `place`, puts into another relation than its target is not read;
    /// none where it puts nothing elsewhere.
    pub fn put_out(tree: &Expression, place: String) -> Option<Finding> {
        let detail = "what its OUTPUT puts INTO".to_string();
        Reading::returned(tree).1.then_some(Finding::NotRead { place, detail })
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

    /// How many there are.
    pub fn total(&self) -> usize {
        self.counts.values().sum()
    }

    /// `value`, a command's JSON object, with the fields that these statements give it: `skipped`,
    /// their number, and `skipped_by`, each keyword with its count.
    pub fn told_in(&self, mut value: Value) -> Value {
        let by = self.counts.iter().map(|(keyword, count)| json!({"keyword": keyword, "count": count}));
        value["skipped"] = json!(self.total());
        value["skipped_by"] = by.collect();
        value
    }

    /// The lines that these statements give a command's text: their number, with the count of
    /// each keyword, and what [`Skipped::advice`] says.
    pub fn lines(&self) -> Vec<String> {
        let listed = listing(self.counts.iter().map(|(keyword, count)| format!("{keyword} {count}")));
        let listed = (!listed.is_empty()).then_some(format!(" ({listed})")).unwrap_or_default();
        let skipped = format!("skipped: {}{listed}", self.total());
        std::iter::once(skipped).chain(self.advice()).collect()
    }

    /// What to do with the queries among these statements, those that begin with one of [`QUERIES`],
    /// which fill nothing; none where there is none.
    pub fn advice(&self) -> Option<String> {
        let queries: usize = QUERIES.iter().filter_map(|keyword| self.counts.get(*keyword)).sum();
        let advice = "neither they nor the names of their files say which relation they fill, so give each as `create \
                      view <relation> as <query>;`; `static-sql-lineage --help` does it for a dbt project";
        (queries > 0).then(|| format!("queries without a target: {queries}; {advice}"))
    }
}

/// The text of a file, from which its statements are cut: its characters, without its comments;
/// its tokens; where its lines start; and its dialect.
pub struct FileText<'g> {
    chars: Vec<char>,
    tokens: Vec<Token>,
    starts: Arc<Vec<usize>>,
    dialect: &'g dyn Grammar,
}

impl<'g> FileText<'g> {
    /// The text that `bytes`, a file's, hold under `dialect`; or why it is not read.
    pub fn read(bytes: &[u8], dialect: &'g dyn Grammar) -> Result<FileText<'g>, String> {
        let text = FileText::decoded(bytes).ok_or("not UTF-8, nor UTF-16 after a byte order mark")?;
        let tokens = dialect.tokens(&text).map_err(|error| error.to_string())?;
        let mut chars: Vec<char> = text.chars().collect();
        workaround::uncommented(&mut chars, &tokens);
        let starts = Arc::new(Place::starts(&chars));
        Ok(FileText { chars, tokens, starts, dialect })
    }

    /// The characters that `bytes` encode: UTF-16 after its byte order mark, which gives its order;
    /// else UTF-8, after its own or none. None where they do not decode.
    pub fn decoded(bytes: &[u8]) -> Option<String> {
        let utf16 = |mark: [u8; 2], unit: fn([u8; 2]) -> u16| {
            let (pairs, rest) = bytes.strip_prefix(&mark)?.as_chunks::<2>();
            let text = char::decode_utf16(pairs.iter().map(|pair| unit(*pair))).collect::<Result<String, _>>();
            Some(text.ok().filter(|_| rest.is_empty()))
        };
        let utf8 = || String::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes).to_vec()).ok();
        let little = utf16([0xFF, 0xFE], u16::from_le_bytes);
        little.or_else(|| utf16([0xFE, 0xFF], u16::from_be_bytes)).unwrap_or_else(utf8)
    }

    /// Whether the token at `at` is the first of its line.
    pub fn opens_line(&self, at: usize) -> bool {
        at == 0 || self.chars[self.tokens[at - 1].span.end..self.tokens[at].span.start].contains(&'\n')
    }

    /// Whether the token at `at` is one of T-SQL's first words of statements, [`CUTS`].
    pub fn opens_statement(&self, at: usize) -> bool {
        let cuts = |word: &str| CUTS.split(' ').any(|cut| word.eq_ignore_ascii_case(cut));
        self.dialect.batches() && word(&self.tokens[at]).is_some_and(cuts)
    }

    /// Whether the tokens at `line`, those of a line, separate two batches of T-SQL, which no
    /// statement holds: a line of `GO`, any case, with an optional count, or a SQLCMD line, whose
    /// first token is `:`.
    pub fn separates(&self, line: &Range<usize>) -> bool {
        let go = |token: &Token| token.token_type == TokenType::Var && token.text.eq_ignore_ascii_case("go");
        match &self.tokens[line.clone()] {
            [colon, ..] if colon.token_type == TokenType::Colon => true,
            [word] => go(word),
            [word, count] => go(word) && count.token_type == TokenType::Number,
            _ => false,
        }
    }

    /// The batches of the text, each its tokens and whether it is one statement: where the
    /// dialect has batches, what stands between the lines that [`FileText::separates`] finds, a
    /// batch that creates or alters one of [`ROUTINES`] being one statement; in any other dialect,
    /// the whole text.
    pub fn batches(&self) -> Vec<(Range<usize>, bool)> {
        let (count, batched) = (self.tokens.len(), self.dialect.batches());
        let breaks: Vec<usize> = (0..count).filter(|&at| self.opens_line(at)).chain([count]).collect();
        let lines: Vec<Range<usize>> = breaks.windows(2).map(|pair| pair[0]..pair[1]).collect();
        let batches = lines.split(|line| batched && self.separates(line)).filter_map(|batch| {
            let batch = batch.first()?.start..batch.last()?.end;
            Some((batch.clone(), batched && self.routine(batch)))
        });
        batches.collect()
    }

    /// Whether the statement whose first tokens are those at `tokens` creates or alters one of
    /// [`ROUTINES`].
    pub fn routine(&self, tokens: Range<usize>) -> bool {
        let kinds: Vec<TokenType> = self.tokens[tokens].iter().take(4).map(|token| token.token_type).collect();
        matches!(kinds.as_slice(),
            [TokenType::Create, TokenType::Or, TokenType::Alter, kind, ..]
            | [TokenType::Create | TokenType::Alter, kind, ..] if ROUTINES.contains(kind))
    }

    /// Where a statement of `batch`, a batch's tokens, `whole` where it is one statement, may end,
    /// each before which token and whether for good: for good at a `;` at depth 0, which no
    /// statement holds, and at the batch's end; else before a token first on its line at depth 0
    /// that [`FileText::opens_statement`]; but at its end alone for one that is one statement.
    pub fn ends(&self, batch: &Range<usize>, whole: bool) -> Vec<(usize, bool)> {
        let mut depth = 0;
        let ends = batch.clone().filter_map(|at| {
            depth += nesting(&self.tokens[at]);
            let semicolon = self.tokens[at].token_type == TokenType::Semicolon;
            let cut = semicolon || self.opens_line(at) && self.opens_statement(at);
            (!whole && depth == 0 && cut).then_some((at, semicolon))
        });
        ends.chain([(batch.end, true)]).collect()
    }

    /// The text of the statement whose tokens are at `tokens`, and its position.
    pub fn statement(&self, tokens: Range<usize>) -> (String, Position) {
        let text = covered(&self.tokens[tokens]);
        let position = Position { starts: Arc::clone(&self.starts), first: text.start, run: None };
        (self.chars[text].iter().collect(), position)
    }

    /// The token before which the statement ends in the window whose tokens are at `tokens`, and
    /// whose parse is `parsed`: a statement's first word, even within a line, where polyglot-sql
    /// stops after a complete one, as [`workaround::stop`] finds it.
    pub fn stop(&self, parsed: &Result<Expression, polyglot_sql::Error>, tokens: Range<usize>) -> Option<usize> {
        let cut = workaround::stop(parsed, self.tokens[tokens.start].span.start, &self.tokens)?;
        (tokens.start < cut && cut < tokens.end && self.opens_statement(cut)).then_some(cut)
    }

    /// Whether `parsed`, the parse of the window whose tokens are at `tokens`, fails at its last
    /// token: it ran out of text.
    pub fn runs_out(&self, parsed: &Result<Expression, polyglot_sql::Error>, tokens: Range<usize>) -> bool {
        let at = parsed.as_ref().err().and_then(polyglot_sql::Error::start);
        at.is_some_and(|at| self.tokens[tokens.start].span.start + at >= self.tokens[tokens.end - 1].span.start)
    }
}

/// A file read as a script: its writes, in reading order, its findings, but for those of
/// the catalog's rule, which are added at their place,
/// and its statements skipped; its declarations whose names read, in order,
/// each with its place, its relation, its columns and the number of findings before it; the
/// targets of its replace writes that do not parse, where their names read; its path, its
/// dialect, and the defaults as they stand.
pub struct Script<'g> {
    pub writes: Vec<Scripted>,
    pub findings: Vec<Finding>,
    pub skipped: Skipped,
    pub declarations: Vec<(String, RelationName, Vec<Name>, usize)>,
    pub untold: Vec<RelationName>,
    path: String,
    dialect: &'g dyn Grammar,
    defaults: Vec<Name>,
}

impl<'g> Script<'g> {
    /// The script that `bytes`, the file at `path`, hold under `dialect`, its names
    /// completed by `defaults` until a `USE` changes them, read against an empty catalog,
    /// since nothing that it keeps of a write depends on one. A file that does not decode or
    /// tokenize is not read.
    pub fn read(path: &str, bytes: &[u8], dialect: &'g dyn Grammar, defaults: Vec<Name>) -> Script<'g> {
        let mut script = Script {
            writes: Vec::new(),
            findings: Vec::new(),
            skipped: Skipped::default(),
            declarations: Vec::new(),
            untold: Vec::new(),
            path: path.to_string(),
            dialect,
            defaults,
        };
        match FileText::read(bytes, dialect) {
            Ok(text) => text.batches().into_iter().for_each(|(batch, whole)| script.batch(&text, batch, whole)),
            Err(detail) => script.findings.push(Finding::NotRead { place: script.path.clone(), detail }),
        }
        script
    }

    /// Reads the statements of `batch`, a batch's tokens in `text`, one statement where it is
    /// `whole`, each parsed as [`parse`] reads it: a window of tokens up to the next of
    /// [`FileText::ends`], which grows over it while its parse runs out of text, unless it is an
    /// end for good, or ends where [`FileText::stop`] says.
    pub fn batch(&mut self, text: &FileText, batch: Range<usize>, whole: bool) {
        let ends = text.ends(&batch, whole);
        let (mut from, mut next) = (batch.start, 0);
        while from < batch.end {
            let (to, hard) = ends[next];
            next += 1;
            if to == from {
                from += usize::from(hard);
                continue;
            }
            let (window, position) = text.statement(from..to);
            let parsed = parse(&window, self.dialect);
            if let Some(cut) = text.stop(&parsed, from..to) {
                let (head, position) = text.statement(from..cut);
                self.statement(parse(&head, self.dialect), &head, position);
                (from, next) = (cut, next - 1);
            } else if hard || !text.runs_out(&parsed, from..to) {
                self.statement(parsed, &window, position);
                from = to + usize::from(hard);
            }
        }
    }

    /// Reads `parsed`, the parse of `text`, a statement of the script at `position`, as
    /// [`Script::parsed`] reads its tree. One that does not parse is refused, reported when its
    /// first words make it a write, the target that it replaces, if any, kept, or a declaration,
    /// a `CREATE TABLE` with no `AS`.
    fn statement(&mut self, parsed: Result<Expression, polyglot_sql::Error>, text: &str, position: Position) {
        let detail = match parsed {
            Ok(tree) => return self.parsed(tree, text, position),
            Err(error) => position.stopped(error),
        };
        let words = Words::read(text, self.dialect);
        let (kinds, write) = (words.kinds_outside(), Write::mode_by_words(&words).is_some());
        let head = kinds.split(|kind| *kind == TokenType::As).next().unwrap_or_default();
        if write || head.first() == Some(&TokenType::Create) && head.contains(&TokenType::Table) {
            self.refuse(text, self.id(&position), detail);
        } else {
            self.skip(text, self.id(&position));
        }
    }

    /// Tells `text`, a write or a declaration whose place is `id`, as refused, for `detail`, and keeps the target that
    /// it replaces, if any.
    fn refuse(&mut self, text: &str, id: String, detail: String) {
        self.findings.push(Finding::Refused { place: id, detail });
        let sql = Sql::of(text, self.dialect, &self.defaults, None);
        self.untold.extend(Write::target_by_words(&sql, &Words::read(text, self.dialect)));
    }

    /// The id of the statement at `position`: its place, after the path of the script.
    fn id(&self, position: &Position) -> String {
        format!("{}:{}", self.path, position.start())
    }

    /// Tells `text`, a statement whose place is `id`, as not read where it runs dynamic SQL, as
    /// [`Script::dynamic`] finds; else counts it as skipped, under its keyword: its first word
    /// past any `(`, in upper case, `-` where its first token is a quoted name or a string;
    /// after `CREATE`, `ALTER` or `DROP`, with the first word after it that is none of those
    /// passed over, as `CREATE INDEX` for `CREATE UNIQUE NONCLUSTERED INDEX`.
    fn skip(&mut self, text: &str, id: String) {
        let words = Words::read(text, self.dialect);
        if Script::dynamic(&words) {
            self.findings.push(Finding::NotRead { place: id, detail: "dynamic SQL".to_string() });
            return;
        }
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

    /// Reads `tree`, the tree of `text`, a statement of the script at `position`: a write, refused where it is of a
    /// form that the tool does not read; or what [`Script::beside`] reads.
    fn parsed(&mut self, tree: Expression, text: &str, position: Position) {
        let (id, defaults) = (self.id(&position), self.defaults.clone());
        match Write::of(id.clone(), &tree, &Sql::of(text, self.dialect, &defaults, None), None) {
            Ok(write) => {
                self.findings.extend(Finding::put_out(&tree, id));
                self.writes.push(Scripted { write, position });
            }
            Err(unread) if Reading::fills(&tree) => self.refuse(text, id, unread.detail),
            Err(_) => self.beside(&tree, text, position),
        }
    }

    /// Reads `tree`, the tree of `text`, a statement of the script at `position` that is no write: a declaration, as
    /// [`Script::declared`] reads it; a `USE`, as [`Script::after_use`] does; dynamic SQL, not read but for the
    /// statement that [`Script::run`] finds; any other statement, skipped.
    pub fn beside(&mut self, tree: &Expression, text: &str, position: Position) {
        let (id, defaults) = (self.id(&position), self.defaults.clone());
        match tree {
            // A `USE` that dynamic SQL runs holds for that SQL alone.
            Expression::Use(used)
                if position.run.is_none()
                    && let Some(defaults) = self.after_use(used, text) =>
            {
                self.defaults = defaults;
            }
            Expression::Execute(execute) if Script::dynamic(&Words::read(text, self.dialect)) => {
                self.execute(execute, text, position, id);
            }
            Expression::CreateTable(create) if Script::declares(create) => {
                self.declare(create, &Sql::of(text, self.dialect, &defaults, None), id);
            }
            _ => self.skip(text, id),
        }
    }

    /// Reads the statement that `execute`, the `EXEC` of dynamic SQL that `text` is, at `position`,
    /// whose place is `id`, runs, where [`Script::run`] finds it and no dynamic SQL runs the `EXEC`
    /// itself; else reports it as not read.
    pub fn execute(&mut self, execute: &ExecuteStatement, text: &str, position: Position, id: String) {
        match Script::run(execute, text, self.dialect).filter(|_| position.run.is_none()) {
            Some((tree, text, offsets)) => self.parsed(tree, &text, position.run(offsets.into_iter())),
            None => self.skip(text, id),
        }
    }

    /// Keeps what `create`, the `CREATE TABLE` that `sql` is, whose place is `id`, declares, as
    /// [`Script::declared`] reads it; or reports it as refused.
    pub fn declare(&mut self, create: &CreateTable, sql: &Sql, id: String) {
        match Script::declared(create, sql) {
            Some((relation, columns)) => self.declarations.push((id, relation, columns, self.findings.len())),
            None => {
                let detail = "a name that it declares does not read".to_string();
                self.findings.push(Finding::Refused { place: id, detail });
            }
        }
    }

    /// The defaults after `used`, the `USE` that `text` is: the parts of its name are what follows
    /// `USE` and the word of its kind, whatever that word. None where it sets no default.
    pub fn after_use(&self, used: &Use, text: &str) -> Option<Vec<Name>> {
        let (words, sql) = (Words::read(text, self.dialect), text.chars().collect::<Vec<_>>());
        let named = words.tokens.iter().skip(1 + usize::from(used.kind.is_some()));
        let named = named.filter(|token| token.token_type != TokenType::Dot);
        let parts: Vec<String> = named.map(|token| sql[token.span.start..token.span.end].iter().collect()).collect();
        self.dialect.after_use(&self.defaults, used.kind, &parts)
    }

    /// Whether the statement whose words are `words` runs dynamic SQL: the `EXEC` of a string or a
    /// variable in parentheses, `EXECUTE IMMEDIATE`, or `sp_executesql`, in any database and under
    /// any schema, what it returns kept or not, and its `EXEC` left out or not, as T-SQL allows
    /// for the first statement of a batch.
    pub fn dynamic(words: &Words) -> bool {
        let exec = ["EXEC", "EXECUTE"].contains(&words.word(0));
        let called = usize::from(exec) + 2 * usize::from(exec && words.word(2) == "=");
        let part = |at: &usize| !words.follow(*at, &["."]) && !words.follow(at + 1, &["."]);
        let procedure = (called..).find(part).and_then(|at| words.tokens.get(at));
        exec && ["(", "IMMEDIATE"].contains(&words.word(1))
            || procedure.is_some_and(|name| name.text.eq_ignore_ascii_case("sp_executesql"))
    }

    /// The statement that `execute`, the `EXEC` that `text` is, runs, as SSMS's existence check
    /// writes it: the national string given as `@statement`, where it parses; with its text, and
    /// the offset in `text` of each of its characters, between the string's quotes, each doubled
    /// quote once. None where `sp_executesql` is called in a database that is named, since the
    /// string then runs there.
    pub fn run(
        execute: &ExecuteStatement,
        text: &str,
        dialect: &dyn Grammar,
    ) -> Option<(Expression, String, Vec<usize>)> {
        let Expression::Table(called) = &execute.this else { return None };
        if called.catalog.is_some() {
            return None;
        }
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

    /// The relation that `create`, the `CREATE TABLE` that `sql` is, declares, and its columns;
    /// none where one of their names does not read.
    pub fn declared(create: &CreateTable, sql: &Sql) -> Option<(RelationName, Vec<Name>)> {
        sql.relation(&create.name).zip(create.columns.iter().map(|column| sql.name(&column.name)).collect())
    }
}

/// The parse of `text`, a statement, under `dialect`, read as [`workaround::given`] reads it, and,
/// in a T-SQL declaration that
/// [`workaround::declared_list`] finds, as [`workaround::without_sparse_or_filestream`] and
/// [`workaround::without_storage_clauses`] read it. Words in strings and quoted names are no
/// clauses' words; comments, newlines and every place are kept.
fn parse(text: &str, dialect: &dyn Grammar) -> Result<Expression, polyglot_sql::Error> {
    let (words, mut chars) = workaround::given(text, dialect);
    if let Some(list) = workaround::declared_list(&words, dialect) {
        workaround::without_sparse_or_filestream(&mut chars, &words, list);
        workaround::without_storage_clauses(&mut chars, &words, list);
    }
    workaround::parsed(&String::from_iter(chars), &words, dialect)
}
