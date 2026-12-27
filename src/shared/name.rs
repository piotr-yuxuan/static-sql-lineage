// SPDX-License-Identifier: EUPL-1.2
//! The names of relations and of their columns, as a dialect reads them.

use std::fmt;
use std::hash::{Hash, Hasher};

use serde::{Serialize, Serializer};

/// One identifier as SQL text under the dialect: its spelling, its text unquoted, and
/// its form normalized by the dialect's rules, on which equality is.
#[derive(Clone, Debug)]
pub struct Name {
    spelling: String,
    text: String,
    normalized: String,
}

impl Name {
    /// The name of these parts, `normalized` by the dialect that reads it.
    pub fn of(spelling: String, text: String, normalized: String) -> Name {
        Name { spelling, text, normalized }
    }

    /// Its text without the quotes, where it is spelled with some.
    pub fn unquoted(&self) -> Option<&str> {
        (self.spelling != self.text).then_some(&self.text)
    }

    /// Whether this name's text matches `pattern` as the engine matches a `*`'s `ILIKE`: `%`
    /// any text, `_` one character, `\` the next one as it is, case ignored. It follows
    /// `star_ilike_matches` of polyglot-sql 0.14.12 (MIT), private there, which an upgrade
    /// of the engine reads again.
    pub fn ilike(&self, pattern: &str) -> bool {
        let text: Vec<char> = self.text.to_lowercase().chars().collect();
        // Whether the pattern read so far matches the first `at` characters, for each `at`.
        let mut matches = vec![false; text.len() + 1];
        matches[0] = true;
        let mut pattern = pattern.to_lowercase().chars().collect::<Vec<_>>().into_iter();
        while let Some(token) = pattern.next() {
            if token == '%' {
                (1..matches.len()).for_each(|at| matches[at] |= matches[at - 1]);
                continue;
            }
            let literal = match token {
                '\\' => pattern.next().or(Some(token)),
                '_' => None,
                token => Some(token),
            };
            for at in (1..matches.len()).rev() {
                matches[at] = matches[at - 1] && literal.is_none_or(|literal| literal == text[at - 1]);
            }
            matches[0] = false;
        }
        matches[text.len()]
    }
}

/// Equality and hashing of `$type` on its field `$key`, and its display and serialization
/// as its spelling.
macro_rules! spelled {
    ($type:ident, $key:ident) => {
        impl PartialEq for $type {
            fn eq(&self, other: &$type) -> bool {
                self.$key == other.$key
            }
        }

        impl Eq for $type {}

        impl Hash for $type {
            fn hash<H: Hasher>(&self, state: &mut H) {
                self.$key.hash(state);
            }
        }

        impl fmt::Display for $type {
            fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str(&self.spelling)
            }
        }

        impl Serialize for $type {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }
    };
}

spelled!(Name, normalized);

/// The name of a relation, of one to three parts: its spelling, its parts as written,
/// and its parts completed by the request's defaults, on which equality is.
#[derive(Clone, Debug)]
pub struct RelationName {
    spelling: String,
    parts: Vec<Name>,
}

impl RelationName {
    /// The relation of the parts `written`, outermost first, completed by the names before them,
    /// `completing`, those that the dialect takes from the defaults.
    pub fn of(completing: &[Name], written: Vec<Name>) -> RelationName {
        let spelling = dotted(written.iter().map(|name| name.spelling.as_str()));
        RelationName { spelling, parts: [completing, &written].concat() }
    }

    /// Its parts, completed, outermost first.
    pub fn parts(&self) -> &[Name] {
        &self.parts
    }
}

spelled!(RelationName, parts);

/// `parts`, those of a relation's name, outermost first, joined by dots.
pub fn dotted<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    parts.collect::<Vec<_>>().join(".")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ilike_matches_as_the_engine_does() {
        let named = |text: &str| Name::of(text.to_string(), text.to_string(), text.to_uppercase());
        let name = named("name");
        let patterns = [("N_ME", true), ("%a%e", true), ("n%", true), ("N_E", false), ("I%", false), ("n\\_me", false)];
        for (pattern, matches) in patterns {
            assert_eq!(name.ilike(pattern), matches, "{pattern}");
        }
        // An escaped `_` is the character itself, which `n_me` has and `name` has not.
        assert!(named("n_me").ilike("n\\_me"));
    }
}
