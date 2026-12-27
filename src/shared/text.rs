// SPDX-License-Identifier: EUPL-1.2
//! What lists and texts have in common, whatever they hold.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::Hash;

use serde::Serialize;

/// The first of `items` that an earlier one equals.
pub fn repeated<T: Eq + Hash + Copy>(items: impl IntoIterator<Item = T>) -> Option<T> {
    let mut seen = HashSet::new();
    items.into_iter().find(|item| !seen.insert(*item))
}

/// Each of `items` that no earlier one equals, in their order.
pub fn unrepeated<T: Eq + Hash + Copy>(items: impl IntoIterator<Item = T>) -> impl Iterator<Item = T> {
    let mut seen = HashSet::new();
    items.into_iter().filter(move |item| seen.insert(*item))
}

/// `items` in runs, each with its key, that of its first item, in the order of these.
pub fn grouped<T, K: Eq + Hash + Clone>(items: impl IntoIterator<Item = T>, key: impl Fn(&T) -> K) -> Vec<(K, Vec<T>)> {
    let mut groups: Vec<(K, Vec<T>)> = Vec::new();
    let mut found = HashMap::new();
    for item in items {
        let key = key(&item);
        let at = *found.entry(key.clone()).or_insert(groups.len());
        if at == groups.len() {
            groups.push((key, Vec::new()));
        }
        groups[at].1.push(item);
    }
    groups
}

/// The text of `items`, such as names, each as it displays, separated by `, `.
pub fn listing(items: impl IntoIterator<Item = impl fmt::Display>) -> String {
    items.into_iter().map(|item| item.to_string()).collect::<Vec<_>>().join(", ")
}

/// The text of `items` as [`listing`] gives it, but only of the first ten, then how many others there
/// are, for a message that no option prints whole.
pub fn briefly(items: impl IntoIterator<Item = impl fmt::Display>) -> String {
    let items: Vec<String> = items.into_iter().map(|item| item.to_string()).collect();
    let others = items.len().saturating_sub(10);
    let first = listing(items.iter().take(10));
    if others == 0 { first } else { format!("{first}, and {others} more") }
}

/// What to ask instead of `text`, which names none of `known`: `; did you mean ` and the three of them
/// that are most like it, the likest first; nothing where none is.
pub fn meant(text: &str, known: impl IntoIterator<Item = String>) -> String {
    let like = |name: &String| strsim::jaro_winkler(&name.to_lowercase(), &text.to_lowercase());
    let mut found: Vec<(f64, String)> = known.into_iter().map(|name| (like(&name), name)).collect();
    found.retain(|(like, _)| *like > 0.85);
    found.sort_by(|(one, name), (other, named)| other.total_cmp(one).then(name.cmp(named)));
    let found = listing(found.iter().take(3).map(|(_, name)| name));
    if found.is_empty() { found } else { format!("; did you mean {found}?") }
}

/// `text`, such as polyglot-sql's message, on one line, each run of white space one space.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text of `value`, such as a kind or a name, as protocol 1 spells it; `-` for none.
pub fn spelled(value: &impl Serialize) -> String {
    let value = serde_json::to_value(value).expect("a part of what is told serializes");
    value.as_str().unwrap_or("-").to_string()
}
