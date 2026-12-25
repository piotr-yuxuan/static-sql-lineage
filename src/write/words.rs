// SPDX-License-Identifier: EUPL-1.2
//! The words of a text of SQL, and the places of its characters.

use std::fmt;
use std::ops::Range;

use polyglot_sql::{Token, TokenType};
use serde::{Serialize, Serializer};

use crate::dialect::Dialect;

/// The tokens of a text of SQL, each with its word in upper case, `""` for a quoted name, a
/// string or a national string, whose text is no word, and with its depth outside its own
/// parentheses: a `(` and its `)` at the depth around them. The three are made together, so that
/// they are always the same text's.
pub struct Words {
    pub tokens: Vec<Token>,
    upper: Vec<String>,
    depths: Vec<i32>,
}

impl Words {
    /// The words of `text` under `dialect`; none where it does not tokenize.
    pub fn read(text: &str, dialect: Dialect) -> Words {
        let tokens = dialect.tokens(text).unwrap_or_default();
        let upper = tokens.iter().map(|token| word(token).unwrap_or_default().to_uppercase()).collect();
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

    /// The depth of the token at `at`.
    pub fn depth(&self, at: usize) -> i32 {
        self.depths[at]
    }

    /// Whether the words from the token at `at` on are `words`.
    pub fn follow(&self, at: usize, words: &[&str]) -> bool {
        words.iter().enumerate().all(|(next, word)| self.word(at + next) == *word)
    }

    /// The first token outside parentheses whose word is one of `words`.
    pub fn outside(&self, words: &[&str]) -> Option<usize> {
        (0..self.tokens.len()).find(|&at| self.depths[at] == 0 && words.contains(&self.word(at)))
    }

    /// The kinds of the tokens outside parentheses.
    pub fn kinds_outside(&self) -> Vec<TokenType> {
        let outside = self.tokens.iter().zip(&self.depths).filter(|(_, depth)| **depth == 0);
        outside.map(|(token, _)| token.token_type).collect()
    }

    /// The token that closes the parenthesis at `open`; none where none does.
    pub fn closing(&self, open: usize) -> Option<usize> {
        (open + 1..self.tokens.len()).find(|&at| self.depths[at] == self.depths[open])
    }

    /// The offsets of the characters of the tokens at `tokens`, from the first's first to the last's
    /// last.
    pub fn span(&self, tokens: Range<usize>) -> Range<usize> {
        self.tokens[tokens.start].span.start..self.tokens[tokens.end - 1].span.end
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

/// Where a character of a text of SQL stands: its offset, and its line and its column, both
/// from 1, counted in characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub offset: usize,
    line: usize,
    column: usize,
}

impl Place {
    /// The place of the character at `offset` in a text whose lines start at `starts`: 0,
    /// then the offset after each `\n`.
    pub fn at(starts: &[usize], offset: usize) -> Place {
        let line = starts.partition_point(|start| *start <= offset);
        Place { offset, line, column: offset - starts[line - 1] + 1 }
    }

    /// Where each line of `chars` starts, as [`Place::at`] reads them: a `\n` ends one, so a
    /// `\r` is its last column.
    pub fn starts(chars: &[char]) -> Vec<usize> {
        let ends = chars.iter().enumerate().filter(|(_, char)| **char == '\n');
        std::iter::once(0).chain(ends.map(|(at, _)| at + 1)).collect()
    }
}

impl fmt::Display for Place {
    /// `<line>:<column>`.
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{}:{}", self.line, self.column)
    }
}

impl Serialize for Place {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}
