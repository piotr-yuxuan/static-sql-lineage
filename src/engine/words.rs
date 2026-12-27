// SPDX-License-Identifier: EUPL-1.2
//! The words of a text of SQL.

use std::cmp::Ordering;
use std::ops::Range;

use polyglot_sql::{Token, TokenType};

use crate::engine::grammar::Grammar;

/// The words of a set operation, whose clause holds its second branch, the first four, which
/// `workaround::HELD` reads too, then the clauses of the set operation's own order and limit.
pub const SETS: [&str; 6] = ["UNION", "INTERSECT", "EXCEPT", "MINUS", "ORDER BY", "LIMIT"];

/// `EXCEPT` after a `*`, as in Databricks's `* EXCEPT (...)`: the columns that the `*` leaves out,
/// and no set operation.
pub const LEFT_OUT: [&str; 2] = ["*", "EXCEPT"];

/// The words that open a query, but a `(`; the last one, in DuckDB alone.
pub const QUERIES: [&str; 3] = ["SELECT", "WITH", "FROM"];

/// The end of `IS DISTINCT FROM` and of `IS NOT DISTINCT FROM`, which compare two values: no `FROM`
/// of a query.
pub const COMPARED: [&str; 2] = ["DISTINCT", "FROM"];

/// The tokens of a text of SQL, each with its word in upper case, `""` for a quoted name, a
/// string or a national string, whose text is no word, and for the `MINUS` of a dialect that has none, which is a
/// name there; and with its depth outside its own
/// parentheses: a `(` and its `)` at the depth around them. The three are made together, so that
/// they are always the same text's.
pub struct Words {
    pub tokens: Vec<Token>,
    upper: Vec<String>,
    depths: Vec<i32>,
}

impl Words {
    /// The words of `text` under `dialect`; none where it does not tokenize.
    pub fn read(text: &str, dialect: &dyn Grammar) -> Words {
        let tokens = dialect.tokens(text).unwrap_or_default();
        let known = |word: &String| word != "MINUS" || dialect.minus().is_some();
        let upper = tokens.iter().map(|token| word(token).unwrap_or_default().to_uppercase());
        let upper = upper.map(|word| Some(word).filter(known).unwrap_or_default()).collect();
        let mut depth = 0;
        let depths = tokens.iter().map(|token| {
            let before = depth;
            depth += nesting(token);
            before.min(depth)
        });
        let depths = depths.collect();
        Words { tokens, upper, depths }
    }

    /// The word of the token at `at`, `""` past the last.
    pub fn word(&self, at: usize) -> &str {
        self.upper.get(at).map_or("", String::as_str)
    }

    /// The word before the token at `at`, `""` for the first of the text that starts at `start`.
    pub fn before(&self, start: usize, at: usize) -> &str {
        if at == start { "" } else { self.word(at - 1) }
    }

    /// The words before the token at `at` in the parentheses that hold it, or in the text, the
    /// nearest first, without those of parentheses within.
    pub fn preceding(&self, at: usize) -> impl Iterator<Item = &str> {
        let held = (0..at).rev().take_while(move |&before| self.depths[before] >= self.depths[at]);
        held.filter(move |&before| self.depths[before] == self.depths[at]).map(|before| self.word(before))
    }

    /// The depth of the token at `at`.
    pub fn depth(&self, at: usize) -> i32 {
        self.depths[at]
    }

    /// The first token of the text that holds the token at `at`: the one after the `(` around it, or
    /// after the word of a set operation, one of the first four of [`SETS`], that comes before it at
    /// its depth; else the first of all.
    pub fn start(&self, at: usize) -> usize {
        let operation =
            |word: usize| SETS[..4].contains(&self.word(word)) && [self.before(0, word), self.word(word)] != LEFT_OUT;
        let bounds = |&before: &usize| match self.depths[before].cmp(&self.depths[at]) {
            Ordering::Less => true,
            Ordering::Equal => operation(before),
            Ordering::Greater => false,
        };
        (0..at).rev().find(bounds).map_or(0, |before| before + 1)
    }

    /// Whether the words from the token at `at` on are `words`.
    pub fn follow(&self, at: usize, words: &[&str]) -> bool {
        words.iter().enumerate().all(|(next, word)| self.word(at + next) == *word)
    }

    /// The first token outside parentheses whose word is one of `words`.
    pub fn outside(&self, words: &[&str]) -> Option<usize> {
        self.among(0..self.tokens.len(), words)
    }

    /// The first of the tokens at `text`, at the depth of the first of them, whose word is one of
    /// `words`: no `FROM` of a comparison, [`COMPARED`], as `INSERT INTO ... REPLACE WHERE` may have
    /// before its query, but that of a branch after `UNION DISTINCT`, where `text` begins so.
    pub fn among(&self, text: Range<usize>, words: &[&str]) -> Option<usize> {
        let compared = |at: usize| at > text.start + 1 && self.follow(at - 1, &COMPARED);
        let found = |at: usize| self.depths[at] == self.depths[text.start] && words.contains(&self.word(at));
        text.clone().find(|&at| found(at) && !compared(at))
    }

    /// The kinds of the tokens outside parentheses.
    pub fn kinds_outside(&self) -> Vec<TokenType> {
        let outside = self.tokens.iter().zip(&self.depths).filter(|(_, depth)| **depth == 0);
        outside.map(|(token, _)| token.token_type).collect()
    }

    /// The kinds of the first tokens, before any `AS` and any `(`: those that say what a statement creates or changes,
    /// but for what the arguments of a function that returns a table come before.
    pub fn head(&self) -> Vec<TokenType> {
        let ended = |kind: &TokenType| matches!(kind, TokenType::As | TokenType::LParen);
        self.tokens.iter().map(|token| token.token_type).take_while(|kind| !ended(kind)).collect()
    }

    /// The token that closes the parenthesis at `open`; none where none does.
    pub fn closing(&self, open: usize) -> Option<usize> {
        (open + 1..self.tokens.len()).find(|&at| self.depths[at] == self.depths[open])
    }

    /// The first word inside the parenthesis at `open`, past those that open right after it.
    pub fn inside(&self, open: usize) -> &str {
        (open + 1..self.tokens.len()).map(|at| self.word(at)).find(|word| *word != "(").unwrap_or("")
    }

    /// The first token that starts at `offset` or after it, the number of tokens where none does.
    pub fn at(&self, offset: usize) -> usize {
        first_at(&self.tokens, offset)
    }
}

/// The first of `tokens` that starts at `offset` or after it, their number where none does.
pub fn first_at(tokens: &[Token], offset: usize) -> usize {
    tokens.partition_point(|token| token.span.start < offset)
}

/// The offsets of the characters that `tokens` cover, from the first's first to the last's last.
pub fn covered(tokens: &[Token]) -> Range<usize> {
    tokens[0].span.start..tokens[tokens.len() - 1].span.end
}

/// How far `token` moves the depth of parentheses: in at `(`, out at `)`.
pub fn nesting(token: &Token) -> i32 {
    i32::from(token.token_type == TokenType::LParen) - i32::from(token.token_type == TokenType::RParen)
}

/// The text of `token` as a word of SQL; none for a quoted name, a string or a national
/// string, whose text is no word.
pub fn word(token: &Token) -> Option<&str> {
    let quoted = [TokenType::QuotedIdentifier, TokenType::String, TokenType::NationalString];
    (!quoted.contains(&token.token_type)).then_some(token.text.as_str())
}
