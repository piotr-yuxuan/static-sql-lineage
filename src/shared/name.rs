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

    /// Whether the engine's text for a name, which drops quotes, is this name's: the one
    /// rule that ignores case, for the engine's reports alone.
    pub fn reported_as(&self, text: &str) -> bool {
        self.text.to_lowercase() == text.to_lowercase()
    }

    /// Whether `other` is another name under the dialect, although the engine, folding case,
    /// takes its text for this one's.
    pub fn apart_by_case(&self, other: &Name) -> bool {
        apart_by_case(self, other, Name::reported_as, &other.text)
    }

    /// Whether this name's text matches `pattern` as the engine matches a `*`'s `ILIKE`: `%`
    /// any text, `_` one character, `\` the next one as it is, case ignored. It follows
    /// `star_ilike_matches` of polyglot-sql 0.14.6 (MIT), private there, which an upgrade
    /// of the engine reads again.
    pub fn ilike(&self, pattern: &str) -> bool {
        let text: Vec<char> = self.text.to_lowercase().chars().collect();
        // Whether the pattern read so far matches the first `at` characters, for each `at`.
        let mut matches: Vec<bool> = (0..=text.len()).map(|at| at == 0).collect();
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

    /// The normalized form, quoted, so that the engine keeps it as it is.
    pub fn quoted(&self) -> String {
        format!("\"{}\"", self.normalized.replace('"', "\"\""))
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
    text: String,
    parts: Vec<Name>,
}

impl RelationName {
    /// The relation of the parts `written`, outermost first, completed by the names before them,
    /// `completing`, those that the dialect takes from the defaults.
    pub fn of(completing: &[Name], written: Vec<Name>) -> RelationName {
        let joined = |part: fn(&Name) -> &String| dotted(written.iter().map(|name| part(name).as_str()));
        let (spelling, text) = (joined(|name| &name.spelling), joined(|name| &name.text));
        RelationName { spelling, text, parts: [completing, &written].concat() }
    }

    /// Its parts, completed, outermost first.
    pub fn parts(&self) -> &[Name] {
        &self.parts
    }

    /// Whether the engine's text for a relation is this name's parts as written, by the
    /// rule of [`Name::reported_as`].
    pub fn reported_as(&self, text: &str) -> bool {
        self.text.to_lowercase() == text.to_lowercase()
    }

    /// Whether `other` is another relation under the dialect, although the engine, folding
    /// case, takes its text for this one's.
    pub fn apart_by_case(&self, other: &RelationName) -> bool {
        apart_by_case(self, other, RelationName::reported_as, &other.text)
    }

    /// The parts, completed, each as [`Name::quoted`] gives it.
    pub fn quoted(&self) -> Vec<String> {
        self.parts.iter().map(Name::quoted).collect()
    }
}

spelled!(RelationName, parts);

/// `parts`, those of a relation's name, outermost first, joined by dots.
pub fn dotted<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    parts.collect::<Vec<_>>().join(".")
}

/// Whether `one` and `other`, two names of one type, differ under the dialect although
/// `reported_as`, the engine's rule for that type, takes `text`, `other`'s text, for `one`.
fn apart_by_case<T: PartialEq>(one: &T, other: &T, reported_as: fn(&T, &str) -> bool, text: &str) -> bool {
    one != other && reported_as(one, text)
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
