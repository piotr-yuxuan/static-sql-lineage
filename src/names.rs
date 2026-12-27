// SPDX-License-Identifier: EUPL-1.2
//! The names of the relations of scripts, short as the commands print them, and read back.

use std::collections::{HashMap, HashSet};

use crate::engine::grammar::Grammar;
use crate::format::Line;
use crate::shared::end::End;
use crate::shared::name::{Name, RelationName, dotted};
use crate::shared::text::{briefly, meant};

/// The relations that scripts name, and how many of them end with each run of last parts; and how many statements of
/// the scripts were not read, any of which may name another.
pub struct Names<'n> {
    dialect: &'n dyn Grammar,
    relations: HashSet<&'n RelationName>,
    endings: HashMap<&'n [Name], usize>,
    unread: usize,
}

impl<'n> Names<'n> {
    /// The names of `relations`, those that scripts name, in `dialect`, beside `unread` statements that were not read.
    pub fn of(
        relations: impl IntoIterator<Item = &'n RelationName>,
        unread: usize,
        dialect: &'n dyn Grammar,
    ) -> Names<'n> {
        let relations: HashSet<&RelationName> = relations.into_iter().collect();
        let mut endings: HashMap<&[Name], usize> = HashMap::new();
        for parts in relations.iter().map(|relation| relation.parts()) {
            (0..parts.len()).for_each(|from| *endings.entry(&parts[from..]).or_default() += 1);
        }
        Names { dialect, relations, endings, unread }
    }

    /// `name` without its quotes, where the dialect reads the same name so; else as it is spelled.
    pub fn plain(&self, name: &Name) -> String {
        let same = |text: &&str| self.dialect.name_spelled(text).is_ok_and(|read| read == *name);
        name.unquoted().filter(same).map_or_else(|| name.to_string(), str::to_string)
    }

    /// `relation` by the fewest of its last parts with which no other relation ends, and which are not
    /// those of another then a column, each as [`Names::plain`] gives it; by all where there are none.
    pub fn short(&self, relation: &RelationName) -> String {
        let parts = relation.parts();
        let alone = |from: &usize| {
            let column_of = self.endings.contains_key(&parts[*from..parts.len() - 1]);
            self.endings.get(&parts[*from..]).is_none_or(|count| *count == 1) && !column_of
        };
        let from = (0..parts.len()).rev().find(alone).unwrap_or(0);
        dotted(parts[from..].iter().map(|part| self.plain(part)).collect::<Vec<_>>().iter().map(String::as_str))
    }

    /// `text`, the spelling of a relation, as [`Names::short`] gives it.
    pub fn shortened(&self, text: &str) -> String {
        self.dialect.relation_spelled(text, &[]).map_or_else(|_| text.to_string(), |relation| self.short(&relation))
    }

    /// `end` as `<relation>.<column>`, each short.
    pub fn end(&self, end: &End) -> String {
        format!("{}.{}", self.short(&end.relation), self.plain(&end.column))
    }

    /// The other relations that may be `relation`, those of which one's parts end with the other's, as `public.s` and
    /// `s`, in the order of their short names.
    pub fn alike(&self, relation: &RelationName) -> Vec<&'n RelationName> {
        let ends = |one: &RelationName, other: &RelationName| one.parts().ends_with(other.parts());
        let others = self.relations.iter().copied().filter(|other| *other != relation);
        let mut others: Vec<_> = others.filter(|other| ends(other, relation) || ends(relation, other)).collect();
        others.sort_by_cached_key(|other| self.short(other));
        others
    }

    /// The line that tells these relations, those that [`Names::alike`] gives; none where there are none.
    pub fn told_apart(&self, relation: &RelationName) -> Option<Line> {
        let others: Vec<String> = self.alike(relation).into_iter().map(|other| self.short(other)).collect();
        let head = format!("told apart, though {} may be the same relation:", self.short(relation));
        (!others.is_empty()).then(|| Line::from(head).with(" ", others))
    }

    /// What to ask instead of `text`, which names no relation, as [`meant`] says it: relations like it, or
    /// like what is before its last part, where that may be a column; and what [`Names::unread`] says.
    pub fn meant(&self, text: &str) -> String {
        let known = |text: &str| meant(text, self.relations.iter().map(|relation| self.short(relation)));
        let found = known(text);
        let before = self.dialect.parts(text).filter(|_| found.is_empty());
        before.map_or(found, |(relation, _)| known(&relation)) + &self.unread()
    }

    /// What says, after the reason why a relation or a column is not known, how many statements that were not read may
    /// name it; nothing where every one was.
    pub fn unread(&self) -> String {
        let unread = format!("; statements that were not read, as `graph` tells them, may name it: {}", self.unread);
        if self.unread > 0 { unread } else { String::new() }
    }

    /// The relation that `text` names: under `defaults`, or by its last parts where they are those of
    /// one relation alone; none where no script names it. Why not: several end with these parts.
    pub fn named(&self, text: &str, defaults: &[Name]) -> Result<Option<RelationName>, String> {
        let read = |defaults| self.dialect.relation_spelled(text, defaults).ok();
        let (Some(whole), Some(last)) = (read(defaults), read(&[])) else { return Ok(None) };
        if self.relations.contains(&whole) {
            return Ok(Some(whole));
        }
        let found = self.relations.iter().filter(|relation| relation.parts().ends_with(last.parts()));
        let mut found: Vec<&RelationName> = found.copied().collect();
        found.sort_by_cached_key(|relation| self.short(relation));
        match found[..] {
            [] => Ok(None),
            [one] => Ok(Some(one.clone())),
            _ => Err(format!("{text} may be any of {}", briefly(found.iter().map(|relation| self.short(relation))))),
        }
    }
}
