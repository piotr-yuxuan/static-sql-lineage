// SPDX-License-Identifier: EUPL-1.2
//! The location part of a write: where each clause of its statement starts and ends, and where
//! the expressions of its output columns do.

use std::ops::Range;

use polyglot_sql::TokenType;
use polyglot_sql::expressions::Expression;
use polyglot_sql::traversal::ExpressionWalk;

use crate::engine::grammar::Grammar;
use crate::engine::steps::{Ancestry, ClauseHead, QueryClause};
use crate::engine::words::{COMPARED, LEFT_OUT, QUERIES, SETS, Words};
use crate::write::{Place, Step};

/// The words that open a clause of a statement, but `WITH`, `GROUP BY`, `ORDER BY` and a join.
const CLAUSES: [&str; 17] = [
    "SELECT",
    "INTO",
    "FROM",
    "WHERE",
    "HAVING",
    "QUALIFY",
    "WINDOW",
    "LIMIT",
    "UNION",
    "EXCEPT",
    "INTERSECT",
    "SET",
    "VALUES",
    "OUTPUT",
    "WHEN",
    "ON",
    "USING",
];

/// The words of a join before its last, one of [`JOINED`].
const JOINS: [&str; 7] = ["INNER", "LEFT", "RIGHT", "FULL", "CROSS", "OUTER", "NATURAL"];

/// The words that end those of a join's clause.
const JOINED: [&str; 2] = ["JOIN", "APPLY"];

/// Words of [`CLAUSES`] that open no clause after the word before them.
const NO_CLAUSE: [[&str; 2]; 2] = [COMPARED, LEFT_OUT];

/// Words that close the clause before them, at its depth, and open none of [`CLAUSES`], each with
/// the word after it: the standard's `FETCH`, T-SQL's `OPTION` and `FOR XML`, `JSON` or
/// `BROWSE`, PostgreSQL's locking `FOR`, and the `WITH` of a view's `CHECK OPTION` or
/// `CASCADED CHECK OPTION`, of PostgreSQL's `[NO] DATA` and of Redshift's `NO SCHEMA BINDING`;
/// not `WITH LOCAL`, which Snowflake's `TIMESTAMP WITH LOCAL TIME ZONE` also writes.
const CLOSING: [[&str; 2]; 14] = [
    ["FETCH", "FIRST"],
    ["FETCH", "NEXT"],
    ["OPTION", "("],
    ["FOR", "UPDATE"],
    ["FOR", "NO"],
    ["FOR", "SHARE"],
    ["FOR", "KEY"],
    ["FOR", "XML"],
    ["FOR", "JSON"],
    ["FOR", "BROWSE"],
    ["WITH", "CHECK"],
    ["WITH", "CASCADED"],
    ["WITH", "NO"],
    ["WITH", "DATA"],
];

/// A clause of a statement: its words; the places of its first and its last
/// character; and the offset of the first character of the text that holds it, the statement's or
/// that inside the parentheses of a query.
pub struct Clause {
    pub keyword: String,
    pub place: Place,
    pub end: Place,
    within: usize,
}

impl Clause {
    /// Whether the clause's text holds the offset `at`, after its first character.
    pub fn holds(&self, at: usize) -> bool {
        self.place.offset < at && at <= self.end.offset
    }
}

/// The location part of a statement: its words, where its lines start, and its clauses in the order
/// of their places.
pub struct Location {
    words: Words,
    starts: Vec<usize>,
    pub clauses: Vec<Clause>,
}

impl Location {
    /// The location part of the statement `sql` under `dialect`: the clauses of each of its texts
    /// that hold a query, the statement's, then that inside each `(` before another or one of [`QUERIES`], up to its
    /// `)`; but for `TRIM (FROM ...)`, which holds none.
    pub fn of(sql: &str, dialect: &dyn Grammar) -> Location {
        let (words, starts) = (Words::read(sql, dialect), Place::starts(&sql.chars().collect::<Vec<_>>()));
        let location = Location { words, starts, clauses: Vec::new() };
        let words = &location.words;
        let query = |word: &str| word == "(" || QUERIES.contains(&word);
        let opens = (0..words.tokens.len())
            .filter(|&at| words.word(at) == "(" && query(words.word(at + 1)) && words.before(0, at) != "TRIM")
            .map(|open| (words.tokens[open].span.end, open + 1..words.closing(open).unwrap_or(words.tokens.len())));
        let texts = std::iter::once((0, 0..words.tokens.len())).chain(opens);
        let mut clauses: Vec<Clause> =
            texts.flat_map(|(within, text)| location.bounds(within, text, dialect)).collect();
        clauses.sort_by_key(|clause| clause.place);
        Location { clauses, ..location }
    }

    /// The clauses of the text whose tokens are at `text`, and whose first character is at
    /// `within`, as [`Location::opened`] finds them under `dialect`: each from its first word
    /// to the last token, but a `;`, before the next clause of the text, or, for a set operation's
    /// word, before the next such word or the set operation's `ORDER BY` or `LIMIT`, else to the
    /// text's end; and no further than [`Location::closer`] says.
    pub fn bounds(&self, within: usize, text: Range<usize>, dialect: &dyn Grammar) -> Vec<Clause> {
        let (tokens, opened) = (&self.words.tokens, self.opened(text.clone(), dialect));
        let bounded = opened.iter().enumerate().map(|(at, (keyword, first))| {
            let operation = SETS[..4].contains(&keyword.as_str());
            let next = opened[at + 1..].iter().find(|(word, _)| !operation || SETS.contains(&word.as_str()));
            let next = next.map_or(text.end, |(_, next)| *next);
            let last = (*first..next).rfind(|&at| tokens[at].token_type != TokenType::Semicolon).unwrap_or(*first);
            let last = self.closer(keyword, *first..last + 1).map_or(last, |closer| closer - 1);
            let (place, end) = (self.place(tokens[*first].span.start), self.place(tokens[last].span.end - 1));
            Clause { keyword: keyword.clone(), place, end, within }
        });
        bounded.collect()
    }

    /// The place of the character at `offset`.
    fn place(&self, offset: usize) -> Place {
        Place::at(&self.starts, offset)
    }

    /// The clauses that the text whose tokens are at `text` opens under `dialect`, each its words
    /// and its first token: outside parentheses and `CASE`, those that [`Location::opens`] finds.
    pub fn opened(&self, text: Range<usize>, dialect: &dyn Grammar) -> Vec<(String, usize)> {
        let words = &self.words;
        let outside = text.clone().next().map(|at| words.depth(at));
        let (mut opened, mut cases) = (Vec::new(), 0);
        for at in text.clone() {
            cases += i32::from(words.word(at) == "CASE") - i32::from(words.word(at) == "END" && cases > 0);
            if cases > 0 || Some(words.depth(at)) != outside {
                continue;
            }
            if let Some(first) = self.opens(text.start, at, dialect) {
                let keyword: Vec<&str> = (first..=at).map(|at| words.word(at)).collect();
                opened.push((keyword.join(" "), first));
            }
        }
        opened
    }

    /// The first token of the clause whose last word is the token at `at`, of a text that starts at
    /// `start`: `WITH` as the text's first word or after `AS`, `GROUP BY`, `ORDER BY`, a join from
    /// its first word to its last, and each word of [`CLAUSES`], or the `MINUS` of `dialect`, but
    /// one that the word before it makes one of [`NO_CLAUSE`]. None for any other token, a word in
    /// a string or a quoted name included.
    pub fn opens(&self, start: usize, at: usize, dialect: &dyn Grammar) -> Option<usize> {
        let before = self.words.before(start, at);
        match self.words.word(at) {
            "WITH" => ["", "AS"].contains(&before).then_some(at),
            "BY" => ["GROUP", "ORDER"].contains(&before).then(|| at - 1),
            word if JOINED.contains(&word) => Some(self.join(start, at)),
            word if NO_CLAUSE.contains(&[before, word]) => None,
            word => (CLAUSES.contains(&word) || dialect.minus() == Some(word)).then_some(at),
        }
    }

    /// The first word of the join whose last is the token at `at`, of a text that starts at
    /// `start`, as [`JOINS`] gives them.
    pub fn join(&self, start: usize, at: usize) -> usize {
        let joins = |at: &usize| JOINS.contains(&self.words.word(*at));
        (start..at).rev().take_while(joins).last().unwrap_or(at)
    }

    /// The first token of `clause`, the tokens of the clause that `keyword` names,
    /// that closes it at its depth and opens no clause: one of [`CLOSING`] with the word after it,
    /// `OFFSET` or `FETCH` before a number, or, in a `WITH`, a `(` after a `)`, which opens its
    /// query past its CTEs; none where none does.
    pub fn closer(&self, keyword: &str, clause: Range<usize>) -> Option<usize> {
        let (words, outside) = (&self.words, self.words.depth(clause.start));
        (clause.start + 1..clause.end).filter(|&at| words.depth(at) == outside).find(|&at| {
            let number = words.tokens.get(at + 1).is_some_and(|next| next.token_type == TokenType::Number);
            let counted = ["OFFSET", "FETCH"].contains(&words.word(at)) && number;
            let queried = keyword == "WITH" && words.follow(at - 1, &[")", "("]);
            CLOSING.contains(&[words.word(at), words.word(at + 1)]) || counted || queried
        })
    }

    /// The first clause but `INTO`, `WITH`, `ORDER BY` and `LIMIT` of the outermost query: of the
    /// statement's text where it has such a clause, else the first that no `WITH` holds, as that of
    /// a query in parentheses past the CTEs of a `WITH`, which [`Location::closer`] ends before
    /// them, and before the subqueries of its `ORDER BY`, `LIMIT`, `OFFSET` or `FETCH`.
    pub fn outermost(&self) -> Option<&Clause> {
        let mut opening = (self.clauses.iter())
            .filter(|clause| !["INTO", "WITH", "ORDER BY", "LIMIT"].contains(&clause.keyword.as_str()));
        let ctes = |at: usize| self.clauses.iter().any(|other| other.keyword == "WITH" && other.holds(at));
        opening.clone().find(|clause| clause.within == 0).or_else(|| opening.find(|clause| !ctes(clause.place.offset)))
    }

    /// The indices of the clauses of the text that holds `clause`, from that clause on.
    pub fn onwards(&self, clause: &Clause) -> impl Iterator<Item = usize> + Clone {
        let (within, first) = (clause.within, clause.place);
        (0..self.clauses.len()).filter(move |&at| self.clauses[at].within == within && self.clauses[at].place >= first)
    }

    /// The clause that `used`, a clause of a query whose steps are `steps`, the piece at `piece` among its
    /// statement's, is or stands in: the first `INTERSECT`, `EXCEPT` or `MINUS` whose text holds the first
    /// clause of its step, as [`Location::opening`] finds it; in a subquery, the clause whose text holds the
    /// outermost subquery's first clause, the innermost; else that of its step that [`Location::by_head`]
    /// finds.
    pub fn clause(&self, used: &QueryClause, steps: &[Step], piece: usize) -> Option<usize> {
        let opening = self.opening(&used.ancestry, steps)?;
        // What an `INSERT` changes stands in clauses that no query of its own opens.
        let changed = piece > 0 && used.ancestry == Ancestry::default() && used.head.words != "WHEN";
        let within = || match used.ancestry.subquery() {
            Some(subquery) => self.holding(self.opening(&subquery, steps)?).next_back(),
            None => self.by_head(opening, used.head).filter(|_| !changed),
        };
        let filtering = |at: &usize| SETS[1..4].contains(&self.clauses[*at].keyword.as_str());
        self.holding(opening).find(filtering).or_else(within)
    }

    /// The indices of the clauses whose text holds the start of `clause`.
    pub fn holding(&self, clause: &Clause) -> impl DoubleEndedIterator<Item = usize> {
        (0..self.clauses.len()).filter(|&at| self.clauses[at].holds(clause.place.offset))
    }

    /// The first clause of the step of `ancestry` of a query whose steps are `steps`: the first at or after its
    /// place; of the outermost query, as [`Location::outermost`] finds it; none for a step without a place.
    pub fn opening(&self, ancestry: &Ancestry, steps: &[Step]) -> Option<&Clause> {
        match steps.iter().find(|step| step.ancestry == *ancestry) {
            Some(step) => step.place.and_then(|at| self.clauses.iter().find(|clause| clause.place >= at)),
            None => self.outermost(),
        }
    }

    /// The clause that `head` is, among those that [`Location::onwards`] gives from `clause`, else those of the
    /// parentheses around the query; for a `WHERE` that they lack, the `ON` of a `MERGE`; and, for a `UNION`, the
    /// innermost whose text holds `clause`, its second branch's first.
    pub fn by_head(&self, clause: &Clause, head: ClauseHead) -> Option<usize> {
        if let Some(at) = head.at {
            return self.by_place(clause, at, head.words);
        }
        let is = |at: &usize| self.clauses[*at].keyword == head.opening();
        if head.words == SETS[0] {
            return self.holding(clause).rfind(is);
        }
        let around = (0..self.clauses.len()).filter(|&at| {
            let other = &self.clauses[at];
            other.within < clause.within && other.place > clause.place
        });
        let merged = |at: &usize| head.words == "WHERE" && self.clauses[*at].keyword == "ON";
        self.onwards(clause).chain(around).find(is).or_else(|| self.onwards(clause).find(merged))
    }

    /// The clause of `words` at `at` among those that [`Location::onwards`] gives from `clause`: the `WHEN`, the
    /// join, or the clause after it for its condition.
    pub fn by_place(&self, clause: &Clause, at: usize, words: &str) -> Option<usize> {
        if words != "WHEN" {
            return self.by_join(clause, at, words != "JOIN");
        }
        self.onwards(clause).filter(|&other| self.clauses[other].keyword == words).nth(at)
    }

    /// The join at `join` among those that [`Location::onwards`] gives from `clause`, or the clause after it for
    /// its `condition`, its `ON` or its `USING`.
    pub fn by_join(&self, clause: &Clause, join: usize, condition: bool) -> Option<usize> {
        let joins = |&at: &usize| JOINED.iter().any(|word| self.clauses[at].keyword.ends_with(word));
        let at = self.onwards(clause).filter(joins).nth(join)?;
        self.onwards(clause).skip_while(|&other| other < at).nth(usize::from(condition))
    }

    /// The places of the first and the last character of the expression of each output column, as
    /// the select list of the outermost query's first clause gives them, where that clause is a
    /// `SELECT`, `tree` being the query's, as [`Location::expression`] reads each item. None where
    /// it reads none of one, the list has no item, or not as many as `count`, the output columns.
    pub fn expressions(&self, tree: &Expression, count: usize) -> Option<Vec<(Place, Place)>> {
        let select = self.outermost().filter(|outermost| outermost.keyword == "SELECT")?;
        let aliases =
            tree.dfs().filter_map(|node| if let Expression::Alias(alias) = node { alias.alias.span } else { None });
        let aliases: Vec<usize> = aliases.map(|span| span.start).collect();
        let listed = self.select_list(select);
        let items = listed.split(|&at| self.words.tokens[at].token_type == TokenType::Comma);
        let places: Option<Vec<_>> = items.map(|item| self.expression(item, &aliases)).collect();
        places.filter(|places| places.len() == count)
    }

    /// The places of the first and the last character of the expression of an item of a select
    /// list, whose tokens at the list's depth are `item`: from its first to its last, but an alias
    /// at its end, one of those that start at `aliases`, with the `AS` before it, or, in T-SQL, an
    /// alias and the `=` after it at its start. None where the item is a `*` or ends with one, or
    /// is empty.
    pub fn expression(&self, item: &[usize], aliases: &[usize]) -> Option<(Place, Place)> {
        let words = &self.words;
        let (mut from, mut to) = (0, item.len().checked_sub(1)?);
        if aliases.contains(&words.tokens[item[to]].span.start) {
            to = to.saturating_sub(1);
            if words.word(item[to]) == "AS" {
                to = to.saturating_sub(1);
            }
        } else if words.word(item[1.min(to)]) == "=" {
            from = 2;
        }
        let (first, last) = (words.tokens[item[from]].span.start, words.tokens[item[to]].span.end - 1);
        let star = [0, 2, item.len() - 1].map(|at| words.tokens[item[at.min(item.len() - 1)]].token_type);
        (!star.contains(&TokenType::Star)).then(|| (self.place(first), self.place(last)))
    }

    /// The tokens at its depth of the select list of `select`, a `SELECT`, from its first item on:
    /// after `SELECT`, `DISTINCT` and `ALL` where they are; then, after `TOP` alone, its count, one
    /// token or the parentheses around it, and `PERCENT` and `WITH TIES` where they are.
    pub fn select_list(&self, select: &Clause) -> Vec<usize> {
        let words = &self.words;
        let (opened, closed) = (words.at(select.place.offset), words.at(select.end.offset + 1));
        let listed: Vec<usize> = (opened..closed).filter(|&at| words.depth(at) == words.depth(opened)).collect();
        let listing: Vec<&str> = listed.iter().map(|&at| words.word(at)).collect();
        let past = |rest: &[&str], skipped: &[&str]| if rest.starts_with(skipped) { skipped.len() } else { 0 };
        let mut from = 1.min(listing.len());
        from += past(&listing[from..], &["DISTINCT"]);
        from += past(&listing[from..], &["ALL"]);
        if past(&listing[from..], &["TOP"]) == 1 {
            from += 1 + past(&listing[from + 1..], &["(", ")"]).max(1);
            from = from.min(listing.len());
            from += past(&listing[from..], &["PERCENT"]);
            from += past(&listing[from..], &["WITH", "TIES"]);
        }
        listed[from..].to_vec()
    }
}
