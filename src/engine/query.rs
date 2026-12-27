// SPDX-License-Identifier: EUPL-1.2
//! The queries that a tree holds, each with what it is made of, as Write reads them and Answer
//! follows them: a plain list, in which a query names another by its index; and what a name in one
//! of them is.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use polyglot_sql::expressions::{
    ClusterBy, Expression, Identifier, Join, JoinKind, OrderBy, Select, SortBy, Star, Subquery, With,
};
use polyglot_sql::traversal::ExpressionWalk;

use crate::engine::sql::Sql;
use crate::engine::steps::{Ancestry, ClauseHead, StepKind};
use crate::engine::workaround;
use crate::shared::name::{Name, RelationName};

/// The queries that a tree holds, the outermost one first; the sources that they read, all together,
/// which each names by their indices; the forms of the tree that their reading does not know; and whether one of
/// these may read a relation that no source names.
#[derive(Default)]
pub struct Queries<'t> {
    pub all: Vec<Queried<'t>>,
    pub sources: Vec<Source>,
    pub unknown: Vec<&'static str>,
    pub may_read_any: bool,
    /// Whether a name that a merged key and other columns have means this key.
    pub prefers_merged: bool,
    /// The index of the query that a node is, by the address of the node: that of the query itself,
    /// and of each pair of parentheses around it.
    at: HashMap<*const Expression, usize>,
}

/// A query of a tree, or what stands in a `FROM` as one: a pivot, a function, a list of `VALUES`, a
/// join in parentheses. The kind of the step that it is, none for the outermost one, for a set
/// operation that is a branch of another, and for what is no step; the name of its step, a CTE's or a
/// derived table's; its ancestry, that of the query around it for what is no step; the clause of that query
/// that holds it; where it stands there, if it may read its names beside its own, as a subquery or a
/// lateral derived table does; its node, without the parentheses around it, and these, the outermost
/// first; the identifier that names it; what it is made of; what its `FROM` shows; its columns; the names that
/// those of them may have whose names nobody can tell, as those that a choice of columns gives; how many of the first
/// ones what is around it takes by their places; and whether an array collects its rows, in their order.
pub struct Queried<'t> {
    pub kind: Option<StepKind>,
    pub name: Option<Name>,
    pub ancestry: Ancestry,
    pub clause: ClauseHead,
    pub within: Option<Stand>,
    pub node: &'t Expression,
    pub parentheses: Vec<&'t Subquery>,
    pub named: Option<&'t Identifier>,
    pub body: Body<'t>,
    pub from: From<'t>,
    pub columns: Heading<Output<'t>>,
    pub unsaid: Heading<Option<Name>>,
    pub taken: usize,
    pub collected: bool,
}

/// A set operation, whichever of the three that the parser keeps apart it is: its word, where it compares the
/// rows of its branches; whether it keeps those of the first one alone; its `WITH`; its branches; whether it
/// pairs their columns by the name of each, and whether in another way that is not by place; and its end.
pub struct Operation<'t> {
    pub compares: Option<&'static str>,
    pub filters: bool,
    pub with: Option<&'t With>,
    pub branches: [&'t Expression; 2],
    pub by_name: bool,
    pub otherwise: bool,
    pub tail: Tail<'t>,
}

/// The end of a query, or of a pair of parentheses around it: the words of the clause that orders its rows,
/// and its keys; those of each clause that counts the rows that it keeps, and its count; and whether it keeps
/// some alone.
#[derive(Default)]
pub struct Tail<'t> {
    pub order: &'static str,
    pub keys: Vec<&'t Expression>,
    pub counts: Vec<(&'static str, &'t Expression)>,
    pub limited: bool,
}

/// What a query is made of.
pub enum Body<'t> {
    /// A `SELECT`.
    Select(&'t Select),
    /// A set operation: its word and the queries whose rows it compares, as all do but a `UNION ALL`; whether its
    /// second branch only decides which rows of the first one stay; whether it pairs the columns of its branches by
    /// their names; and its branches.
    Set { compares: Option<(&'static str, [usize; 2])>, filters: bool, by_name: bool, branches: [usize; 2] },
    /// A list of `VALUES`, or a join in parentheses: nothing of its own decides its rows.
    Plain,
    /// A function that gives rows, by its name as it is written, or, without one, a walk into a value; and
    /// what it reads.
    Function(Option<String>, Vec<&'t Expression>),
    /// A pivot, which groups the rows of what it reads by the columns that it does not name; or an unpivot,
    /// which leaves out those whose listed columns are null, but where it says that it keeps them: the
    /// columns, or the names, that decide its rows so.
    Pivot(Vec<Seen>, Vec<&'t Expression>),
    /// A query of a form that its reading does not know.
    Unread,
}

/// What a `FROM` gives: its sources, those that it lists then those of its joins, by their indices; its
/// joins; and the columns that its sources show together, in the order in which a `*` lists them.
#[derive(Default)]
pub struct From<'t> {
    pub sources: Vec<usize>,
    pub joins: Vec<Condition<'t>>,
    pub shown: Vec<Shown>,
}

/// The columns of a query or of a source: those that are known; how many of the first of these are known to stand
/// at their place; and whether they are all, or else the relation that leaves the others unknown, if it is one.
#[derive(Clone)]
pub struct Heading<T> {
    pub known: Vec<T>,
    pub placed: usize,
    pub all: Result<(), Option<RelationName>>,
}

/// One of the sources of a query: the names by which a column is qualified, its alias, or the parts of the relation's,
/// none for a derived table without an alias; what it is; the names of its columns, after the list of its alias; how
/// many of the first of these that list takes by their places; and whether only the condition of its join sees them, as
/// those of the right side of a semi-join or of an anti-join.
pub struct Source {
    pub parts: Vec<Name>,
    pub what: Origins,
    pub columns: Heading<Option<Name>>,
    pub taken: usize,
    pub hidden: bool,
}

/// What a source takes its columns from.
pub enum Origins {
    /// A relation, as it is named, or as it is known, with its columns, as far as they are.
    Relation(RelationName, Vec<Name>),
    /// A query.
    Query(usize),
}

/// A join: the clause that it is; the sources that its condition sees, those since the last comma; and the
/// keys that its `USING` or its `NATURAL` pairs.
pub struct Condition<'t> {
    pub join: &'t Join,
    pub clause: ClauseHead,
    pub sees: Range<usize>,
    pub keys: Vec<Paired>,
}

impl Condition<'_> {
    /// Where the condition of this join of the query at `query` stands, which reads the aliases of its items if it
    /// reads `aliases`.
    pub fn stand(&self, query: usize, aliases: bool) -> Stand {
        Stand { sees: Some(self.sees.clone()), ..Stand::of(query, aliases) }
    }
}

/// A key of a join: what it is on the left and on the right; and why it is not known what it is on a
/// side whose columns are known, if it is not.
pub struct Paired {
    pub sides: [Seen; 2],
    pub missing: Option<String>,
}

/// A column that the sources of a query show: its name, if it has one; and what it is.
#[derive(Clone)]
pub struct Shown {
    pub name: Option<Name>,
    pub seen: Seen,
}

/// What a column that the sources of a query show is.
#[derive(Clone, PartialEq)]
pub enum Seen {
    /// A column of a source, each by its index.
    Column(usize, usize),
    /// The key that a join merges from its two sides, by the rows that it keeps.
    Merged(Unmatched, Box<[Seen; 2]>),
    /// A column of a source whose columns are unknown.
    Unknown,
}

/// Which rows a join keeps without a match: none, all those of a side, or all.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unmatched {
    Neither,
    Left,
    Right,
    Both,
}

/// An output column of a query: its name, if it has one; the one that the query itself knows it by, where the
/// list after its step gives it another; the item of the select list, by its index there, that gives this name as an
/// alias, if one does; and what gives it.
#[derive(Clone)]
pub struct Output<'t> {
    pub name: Option<Name>,
    pub own: Option<Option<Name>>,
    pub alias: Option<usize>,
    pub value: Value<'t>,
}

/// What gives an output column.
#[derive(Clone)]
pub enum Value<'t> {
    /// An item of a select list, by its index there, or what a `*` puts in the place of a column.
    Item(usize, &'t Expression),
    /// A column that a `*` lists, or that a pivot keeps; and whether only without a part of its value.
    Listed(Seen, bool),
    /// The columns of the two branches of a set operation, by their indices, none where one has none.
    Branches([Option<usize>; 2]),
    /// One of several expressions for each row, as in a list of `VALUES`.
    Each(Vec<&'t Expression>),
    /// What a function or an aggregate computes from expressions.
    Computed(Vec<&'t Expression>),
}

/// Where an expression stands: in a query; in the condition of a join that sees some of its sources
/// alone, if any; the number of its select list's items whose aliases it may read; and, in a `HAVING` outside
/// an aggregate, the columns that the query groups by, which alone come there before these aliases.
#[derive(Clone, Default)]
pub struct Stand {
    pub query: usize,
    pub sees: Option<Range<usize>>,
    pub items: usize,
    pub grouped: Option<Vec<Seen>>,
}

/// What a name in an expression is.
pub enum Named {
    /// A column that the sources of a query show; and whether the name goes on into its value.
    Column(Seen, bool),
    /// An output column of a query, by its alias; and whether the name goes on into its value.
    Alias(usize, usize, bool),
    /// A column of the source that alone may have it, some of whose columns are unknown.
    Untold(usize),
    /// Nothing known, and why.
    Unresolved(String),
    /// Nothing: its first part names no source.
    Unqualified,
}

impl Stand {
    /// Where an expression of the query at `query` stands, which reads the aliases of its items if it reads
    /// `aliases`.
    pub fn of(query: usize, aliases: bool) -> Stand {
        Stand { query, items: if aliases { usize::MAX } else { 0 }, ..Stand::default() }
    }

    /// The same place in the item at `item` of the select list, which reads the aliases before its own alone.
    pub fn in_item(&self, item: usize) -> Stand {
        Stand { items: self.items.min(item), ..self.clone() }
    }

    /// Whether `named`, what a name is among the columns of the sources there, comes before an alias.
    pub fn first(&self, named: &Named) -> bool {
        match (&self.grouped, named) {
            (None, _) => true,
            (Some(grouped), Named::Column(seen, _)) => grouped.contains(seen),
            _ => false,
        }
    }
}

impl<'t> Queries<'t> {
    /// The index of the query that `node` is, if it is one.
    pub fn at(&self, node: &Expression) -> Option<usize> {
        self.at.get(&std::ptr::from_ref(node)).copied()
    }

    /// Records that `node` is the query at `index`, or parentheses around it.
    pub fn stands(&mut self, node: &'t Expression, index: usize) {
        self.at.insert(std::ptr::from_ref(node), index);
    }

    /// The sources of the query at `index`, each with its index.
    pub fn read_by(&self, index: usize) -> impl Iterator<Item = (usize, &Source)> {
        self.all[index].from.sources.iter().map(|at| (*at, &self.sources[*at]))
    }

    /// The sources that a name written at `stand` may read, each with its index: those of its query, but the ones
    /// that only the condition of their join sees, unless it stands there.
    pub fn seen_at<'a>(&'a self, stand: &'a Stand) -> impl Iterator<Item = (usize, &'a Source)> {
        let sees = |at: usize| stand.sees.as_ref().is_some_and(|sees| sees.contains(&at));
        self.read_by(stand.query).filter(move |(at, source)| !source.hidden || sees(*at))
    }

    /// The one of `sources` that `parts` names, by its last parts, or that is alone, where it gives no part: none
    /// where there is none, and why it is not known where there are several.
    pub fn qualifying<'a>(
        &self,
        sources: impl Iterator<Item = (usize, &'a Source)>,
        parts: &[Name],
    ) -> Option<Result<(usize, &'a Source), String>> {
        let mut named = sources.filter(|(_, source)| source.parts.ends_with(parts));
        let first = named.next()?;
        let several = || {
            parts.last().map_or("nothing names one of several sources".to_string(), |name| {
                format!("{name} may name several sources")
            })
        };
        Some(if named.next().is_none() { Ok(first) } else { Err(several()) })
    }

    /// The output columns that `star`, the item at `at` of a select list over `from`, or an argument in one,
    /// stands for, as `sql` writes it: all that the sources show, or those of the one that it names, but for those
    /// that it leaves out. A merged key of which it leaves out the first side alone stands where another side does:
    /// their places are known where the dialect leaves the other keys in theirs. What a `REPLACE` puts in the place of
    /// several columns of one name stands once, in the place of the first, where the dialect numbers such names.
    pub fn starred(&self, from: &From<'t>, (at, star): (usize, &'t Star), sql: &Sql) -> Heading<Output<'t>> {
        let shown = match &star.table {
            None => from.starred(self),
            Some(table) => from.starred_of(&workaround::qualified(table, sql), self),
        };
        let except = star.except.iter().flatten().map(|other| workaround::qualified(other, sql));
        let except: Vec<Vec<Name>> = except.collect();
        let mut replaced = HashSet::new();
        let listed = shown.kept(|shown| {
            let (part, side, moved) = self.stars(from, (star, &except), &shown)?;
            let output = Output::restarred((at, star), shown.name, Value::Listed(shown.seen, part), sql);
            let again = matches!(output.value, Value::Item(_, by) if !replaced.insert(std::ptr::from_ref(by)));
            (!again || !sql.dialect.numbers_names()).then_some((side, moved, output))
        });
        listed.moved(!sql.dialect.keys_first())
    }

    /// Whether `star`, over `from`, lists the column `shown` without a part of its value, `except` being the names
    /// that it leaves out; the first side of it, a key, that it lists; and whether this is another than the first
    /// one of all. None where it lists no side of it.
    pub fn stars(
        &self,
        from: &From,
        (star, except): (&Star, &[Vec<Name>]),
        shown: &Shown,
    ) -> Option<(bool, Seen, bool)> {
        let liked = |like: &String| shown.name.as_ref().is_some_and(|name| name.ilike(like));
        let said = |side: &Shown| except.iter().filter_map(|parts| self.excepts(from, parts, side)).collect();
        let sides = shown.sides();
        let said: Vec<Vec<bool>> = sides.iter().map(said).collect();
        let first =
            said.iter().position(|said| !said.contains(&true)).filter(|_| star.ilike.as_ref().is_none_or(liked))?;
        Some((said.iter().any(|said| said.contains(&false)), sides[first].seen.clone(), first > 0))
    }

    /// Whether `parts`, a name that a `*` over `from` leaves out, is `shown`, a column of one source, or only a part
    /// of its value; none where it is neither.
    pub fn excepts(&self, from: &From, parts: &[Name], Shown { name, seen }: &Shown) -> Option<bool> {
        let (last, qualifier) = parts.split_last()?;
        let is = |part: &Name| name.as_ref() == Some(part);
        if qualifier.is_empty() {
            return is(last).then_some(true);
        }
        match self.qualifying(from.sources.iter().map(|at| (*at, &self.sources[*at])), qualifier) {
            Some(Ok((at, _))) => (is(last) && seen.among(&(at..at + 1)).is_some()).then_some(true),
            _ => is(&parts[0]).then_some(false),
        }
    }

    /// `query`, then the one that it holds in parentheses, or of which it takes a sample, and so on to the one
    /// that holds none so.
    pub fn parenthesized(query: &Expression) -> impl Iterator<Item = &Expression> {
        std::iter::successors(Some(query), |query| match query {
            Expression::Subquery(held) => Some(&held.this),
            Expression::Paren(held) => Some(&held.this),
            Expression::TableSample(held) => held.this.as_deref(),
            _ => None,
        })
    }

    /// The `WITH` of `node`, a query, if it has one.
    pub fn with(node: &'t Expression) -> Option<&'t With> {
        match node {
            Expression::Select(select) => select.with.as_ref(),
            Expression::Pivot(pivot) => pivot.with.as_ref(),
            node => Operation::of(node)?.with,
        }
    }

    /// Whether `node` is a query: a `SELECT`, a set operation, or one of these in parentheses.
    pub fn is(node: &Expression) -> bool {
        matches!(node, Expression::Select(_) | Expression::Subquery(_)) || Operation::of(node).is_some()
    }

    /// What `node`, a pivot or an unpivot, reads; none for any other expression.
    pub fn pivoted(node: &Expression) -> Option<&Expression> {
        match node {
            Expression::Pivot(pivot) => Some(&pivot.this),
            Expression::Unpivot(unpivot) => Some(&unpivot.this),
            _ => None,
        }
    }

    /// The queries that the rows of the one at `index` come from, by its sources or its branches.
    pub fn inputs(&self, index: usize) -> Vec<usize> {
        if let Body::Set { branches, .. } = &self.all[index].body {
            return branches.to_vec();
        }
        let queries = self.read_by(index).filter_map(|(_, source)| match source.what {
            Origins::Query(query) => Some(query),
            Origins::Relation(..) => None,
        });
        queries.collect()
    }

    /// Whether the rows of the query at `index` are made into one value, in their order: an array, or the text of
    /// T-SQL's `FOR XML` or `FOR JSON`.
    pub fn collects(&self, index: usize) -> bool {
        let query = &self.all[index];
        let written =
            matches!(query.body, Body::Select(select) if !(select.for_xml.is_empty() && select.for_json.is_empty()));
        query.collected || written
    }

    /// The ends of the query at `index`, its own first, then those of the parentheses around it, the
    /// innermost first.
    pub fn tails(&self, index: usize) -> Vec<Tail<'t>> {
        let query = &self.all[index];
        let own = match query.node {
            Expression::Select(select) => Tail::of_select(select),
            node => Operation::of(node).map(|operation| operation.tail).unwrap_or_default(),
        };
        std::iter::once(own).chain(query.parentheses.iter().rev().map(|around| Tail::around(around))).collect()
    }

    /// Whether only the condition of its join sees `seen`.
    pub fn hides(&self, seen: &Seen) -> bool {
        match seen {
            Seen::Column(source, _) => self.sources[*source].hidden,
            Seen::Merged(_, sides) => sides.iter().any(|side| self.hides(side)),
            Seen::Unknown => false,
        }
    }

    /// The names of `shown`, but for what a join hides.
    pub fn names_of(&self, shown: &[Shown]) -> Vec<Name> {
        shown.iter().filter(|shown| !self.hides(&shown.seen)).filter_map(|shown| shown.name.clone()).collect()
    }

    /// What `node` holds outside the queries in it, itself among them, but for what stands in one that `stops`.
    pub fn outside<'e>(&self, node: &'e Expression, stops: impl Fn(&Expression) -> bool) -> Vec<&'e Expression> {
        let (mut pending, mut found) = (vec![node], Vec::new());
        while let Some(node) = pending.pop() {
            if self.at(node).is_none() {
                found.push(node);
                pending.extend(node.children().into_iter().filter(|_| !stops(node)));
            }
        }
        found
    }

    /// The names of columns, and the paths into their values, that `node`, parsed from `sql`, holds outside the
    /// queries in it.
    pub fn names_in<'e>(&self, node: &'e Expression, sql: &Sql) -> Vec<&'e Expression> {
        let held = self.outside(node, |node| sql.names(node)).into_iter();
        held.filter(|node| sql.names(node)).collect()
    }

    /// The columns of the sources of the query at `index` that the names in `nodes`, parsed from `sql`, name, with
    /// those that the names in the queries that these hold mean there.
    pub fn columns_named(&self, index: usize, nodes: &[&Expression], sql: &Sql) -> Vec<Seen> {
        let named = self.standing(index, nodes).into_iter().flat_map(|(query, node)| {
            self.names_in(node, sql).into_iter().map(move |name| (Stand { query, ..Stand::default() }, name))
        });
        let seen = named.filter_map(|(stand, name)| match self.named(&stand, &sql.path(name)?) {
            Named::Column(seen, _) => Some(seen),
            _ => None,
        });
        seen.collect()
    }

    /// Each of `nodes`, which stand in the query at `index`, then what each query that they hold is made of; with
    /// the index of the query in which it stands.
    pub fn standing<'n>(&self, index: usize, nodes: &[&'n Expression]) -> Vec<(usize, &'n Expression)>
    where
        't: 'n,
    {
        let held = nodes.iter().flat_map(|node| node.dfs()).filter_map(|node| self.at(node));
        let held = held.flat_map(|query| self.all[query].node.children().into_iter().map(move |node| (query, node)));
        nodes.iter().map(|node| (index, *node)).chain(held).collect()
    }

    /// The offset of the first name, a column, a relation or an alias, that `query`, one of its own, or its
    /// first branch, writes outside the steps that it holds; none where it writes none.
    pub fn first_name(&self, query: &Queried) -> Option<usize> {
        if let Body::Set { branches: [first, _], .. } = &query.body {
            return self.first_name(&self.all[*first]);
        }
        let (mut pending, mut names) = (query.node.children(), Vec::new());
        while let Some(node) = pending.pop() {
            names.extend(match node {
                Expression::Column(column) => column.span.or(column.name.span),
                Expression::Table(table) => table.name.span,
                Expression::Alias(alias) => alias.alias.span,
                _ => None,
            });
            if self.at(node).is_none_or(|at| self.all[at].kind.is_none()) {
                pending.extend(node.children());
            }
        }
        names.iter().map(|span| span.start).min()
    }

    /// The relations that its queries read, as they are named or known, in the order of the queries.
    pub fn relations(&self) -> impl Iterator<Item = &RelationName> {
        (0..self.all.len()).flat_map(|index| self.read_by(index)).filter_map(|(_, source)| match &source.what {
            Origins::Relation(relation, _) => Some(relation),
            Origins::Query(_) => None,
        })
    }

    /// What `parts`, a name written at `stand`, is: in its query, as [`Queries::named_in`] says, else in
    /// that around it, and so on; but no column of a source that holds the name itself, as a function does its
    /// arguments.
    pub fn named(&self, stand: &Stand, parts: &[Name]) -> Named {
        let other = |named: &Named| match named {
            Named::Column(Seen::Column(at, _), _) | Named::Untold(at) => !self.holds(*at, stand),
            _ => true,
        };
        match (self.around(stand).find_map(|around| self.named_in(around, parts).filter(other)), parts) {
            (Some(found), _) => found,
            (None, [name]) => Named::Unresolved(format!("no source has a column {name}")),
            (None, _) if self.may_read_unknown(stand) => {
                Named::Unresolved(format!("{} names no source, and the columns of one are unknown", parts[0]))
            }
            (None, _) => Named::Unqualified,
        }
    }

    /// Where a name written at `stand` may be read: there, then around the query that holds it, and so on.
    pub fn around<'a>(&'a self, stand: &'a Stand) -> impl Iterator<Item = &'a Stand> {
        std::iter::successors(Some(stand), |stand| self.all[stand.query].within.as_ref())
    }

    /// Whether the source at `at` holds what is written at `stand`.
    pub fn holds(&self, at: usize, stand: &Stand) -> bool {
        let Origins::Query(query) = self.sources[at].what else { return false };
        self.around(stand).any(|around| around.query == query)
    }

    /// Whether a source that a name written at `stand` may read has columns whose names are unknown.
    pub fn may_read_unknown(&self, stand: &Stand) -> bool {
        let mut read = self.around(stand).flat_map(|around| self.seen_at(around));
        read.any(|(at, source)| source.columns.lacks_names() && !self.holds(at, stand))
    }

    /// What `parts` is in the query of `stand`: the column of a source that its first parts name; a column
    /// that its sources show, then the alias of an item, that its first part names; or a name that only a
    /// source some of whose columns are unknown may give. None where it is none, but of a set operation, whose
    /// clauses read no name around it that stands alone.
    fn named_in(&self, stand: &Stand, parts: &[Name]) -> Option<Named> {
        let query = &self.all[stand.query];
        if matches!(query.body, Body::Set { .. }) {
            let found = query.first(&parts[0]).map(|column| Named::Alias(stand.query, column, parts.len() > 1));
            let missing = Named::Unresolved(format!("the first branch gives no column {}", parts[0]));
            return found.or((parts.len() == 1).then_some(missing));
        }
        let alias = || Some(Named::Alias(stand.query, self.alias(stand, &parts[0])?, parts.len() > 1));
        let shown = || self.shown(stand, parts);
        let found = self.qualified(stand, parts).or_else(|| shown().filter(|named| stand.first(named))).or_else(alias);
        found.or_else(shown).or_else(|| self.untold(stand, parts))
    }

    /// What `parts`, a name written at `stand`, is by its first ones, the most of them that name a source there: a
    /// column of this source, by the part after them; none where they name none.
    pub fn qualified(&self, stand: &Stand, parts: &[Name]) -> Option<Named> {
        (1..parts.len()).rev().find_map(|count| {
            let (at, source) = match self.qualifying(self.seen_at(stand), &parts[..count])? {
                Ok(named) => named,
                Err(several) => return Some(Named::Unresolved(several)),
            };
            let column = source.columns.known.iter().position(|column| column.as_ref() == Some(&parts[count]));
            Some(match column {
                Some(column) => Named::Column(Seen::Column(at, column), parts.len() > count + 1),
                None if source.columns.lacks_names() => Named::Untold(at),
                None => Named::Unresolved(format!("{} has no column {}", parts[count - 1], parts[count])),
            })
        })
    }

    /// The column at `place`, from 1, of the source that `source` names at `stand`, or of the one source there
    /// where it names none; a gap where there is none, or one of several.
    pub fn at_place(&self, stand: &Stand, source: Option<&Name>, place: usize) -> Named {
        let Some(Ok((at, read))) = self.qualifying(self.seen_at(stand), source.map_or(&[], std::slice::from_ref))
        else {
            return Named::Unresolved(format!("${place} may be a column of several sources, or of none"));
        };
        match place.checked_sub(1).filter(|column| *column < read.columns.placed) {
            Some(column) => Named::Column(Seen::Column(at, column), false),
            None if !read.columns.all_placed() => Named::Untold(at),
            None => Named::Unresolved(format!("no source has a column ${place}")),
        }
    }

    /// The column that the sources of the query of `stand` show by the first of `parts`, those that it sees
    /// first; none where they show none.
    pub fn shown(&self, stand: &Stand, parts: &[Name]) -> Option<Named> {
        let shown = self.all[stand.query].from.shown.iter();
        let named: Vec<&Seen> =
            shown.filter(|shown| shown.name.as_ref() == Some(&parts[0])).map(|shown| &shown.seen).collect();
        let sees = stand.sees.iter();
        let mut found: Vec<Seen> = sees.flat_map(|sees| named.iter().filter_map(|seen| seen.among(sees))).collect();
        if found.is_empty() {
            found = named.into_iter().filter(|seen| !self.hides(seen)).cloned().collect();
        }
        if found.is_empty() {
            return None;
        }
        Some(self.meant(found).map_or_else(
            || Named::Unresolved(format!("{} may be a column of several sources", parts[0])),
            |seen| Named::Column(seen, parts.len() > 1),
        ))
    }

    /// The one of `seen`, which have one name, that this name alone means; none where it may be any of several.
    pub fn meant(&self, mut seen: Vec<Seen>) -> Option<Seen> {
        let merged = |seen: &&Seen| matches!(seen, Seen::Merged(..));
        if self.prefers_merged && seen.iter().filter(merged).count() == 1 {
            seen.retain(|seen| merged(&seen));
        }
        seen.pop().filter(|_| seen.is_empty())
    }

    /// What the first of `parts`, which no source shows at `stand`, may be: a column of the one source there
    /// that has unknown ones, where it stands alone or is a function, whose alias it may be too; what
    /// nobody can tell, where another source stands beside it; none where all columns are known.
    pub fn untold(&self, stand: &Stand, parts: &[Name]) -> Option<Named> {
        let named = |source: &Source| source.parts.last() == Some(&parts[0]);
        if let Some((at, _)) = self.seen_at(stand).find(|(_, source)| self.gives_rows(source) && named(source)) {
            return Some(Named::Untold(at));
        }
        let mut unknown = self.seen_at(stand).filter(|(_, source)| source.columns.lacks_names());
        let (at, source) = unknown.next()?;
        let alone = self.gives_rows(source) || self.seen_at(stand).count() == 1;
        if alone && unknown.next().is_none() {
            return Some(Named::Untold(at));
        }
        let detail = format!("{} may be a column of a source that is unknown", parts[0]);
        (parts.len() == 1).then_some(Named::Unresolved(detail))
    }

    /// Whether a gap says already why columns of `source` are unknown: that nobody describes the relation, or that the
    /// function is not followed.
    pub fn accounted_for(&self, source: &Source) -> bool {
        matches!(source.columns.all, Err(Some(_))) || self.gives_rows(source)
    }

    /// Whether `source` is a function that gives rows, whose columns are all computed from what it reads.
    pub fn gives_rows(&self, source: &Source) -> bool {
        matches!(source.what, Origins::Query(query) if matches!(self.all[query].body, Body::Function(..)))
    }

    /// The last output column that the alias `name` names, as DuckDB reads it, among those of the items that `stand`
    /// may read.
    pub fn alias(&self, stand: &Stand, name: &Name) -> Option<usize> {
        let aliased = |column: &Output| column.alias.is_some_and(|item| item < stand.items);
        let known = &self.all[stand.query].columns.known;
        known.iter().rposition(|column| aliased(column) && column.called() == Some(name))
    }
}

impl<'t> Operation<'t> {
    /// The set operation that `node` is, if it is one.
    pub fn of(node: &'t Expression) -> Option<Operation<'t>> {
        // The parser gives each its own type, of the same fields.
        macro_rules! operation {
            ($set:expr, $compares:expr, $filters:expr) => {
                Operation {
                    compares: $compares,
                    filters: $filters,
                    with: $set.with.as_ref(),
                    branches: [&$set.left, &$set.right],
                    by_name: $set.by_name,
                    otherwise: $set.corresponding || $set.strict || $set.side.is_some() || !$set.on_columns.is_empty(),
                    tail: Tail::of(
                        (&$set.order_by, &$set.sort_by, &$set.cluster_by),
                        ($set.limit.iter().map(|count| ("LIMIT", &**count)))
                            .chain($set.offset.iter().map(|count| ("OFFSET", &**count))),
                    ),
                }
            };
        }
        Some(match node {
            Expression::Union(set) => operation!(set, (!set.all).then_some("UNION"), false),
            Expression::Intersect(set) => operation!(set, Some("INTERSECT"), true),
            Expression::Except(set) => operation!(set, Some("EXCEPT"), true),
            _ => return None,
        })
    }
}

impl<'t> Tail<'t> {
    /// The end that `order`, `sort` and `cluster` order, and that `counts` limit.
    fn of(
        (order, sort, cluster): (&'t Option<OrderBy>, &'t Option<SortBy>, &'t Option<ClusterBy>),
        counts: impl Iterator<Item = (&'static str, &'t Expression)>,
    ) -> Tail<'t> {
        let ordered = order.iter().flat_map(|order| &order.expressions);
        let sorted = sort.iter().flat_map(|sort| &sort.expressions);
        let clustered = cluster.iter().flat_map(|cluster| &cluster.expressions);
        let counts: Vec<_> = counts.filter(|(_, count)| !unlimited(count)).collect();
        let keys = ordered.chain(sorted).chain(clustered);
        let order = match (sort, cluster) {
            (Some(_), _) => "SORT BY",
            (_, Some(_)) => "CLUSTER BY",
            _ => "ORDER BY",
        };
        Tail { order, keys: keys.map(|key| &key.this).collect(), limited: !counts.is_empty(), counts }
    }

    /// The end of `select`.
    pub fn of_select(select: &'t Select) -> Tail<'t> {
        let counts = select.limit.iter().map(|limit| ("LIMIT", &limit.this));
        let counts = counts.chain(select.offset.iter().map(|offset| ("OFFSET", &offset.this)));
        let counts = counts.chain(select.fetch.iter().flat_map(|fetch| &fetch.count).map(|count| ("FETCH", count)));
        let counts = counts.chain(select.top.iter().map(|top| ("TOP", &top.this)));
        let tail = Tail::of((&select.order_by, &select.sort_by, &select.cluster_by), counts);
        Tail { limited: tail.limited || select.fetch.is_some() || select.distinct_on.is_some(), ..tail }
    }

    /// The end of `around`, a pair of parentheses.
    fn around(around: &'t Subquery) -> Tail<'t> {
        let counts = around.limit.iter().map(|limit| ("LIMIT", &limit.this));
        let counts = counts.chain(around.offset.iter().map(|offset| ("OFFSET", &offset.this)));
        Tail::of((&around.order_by, &around.sort_by, &around.cluster_by), counts)
    }
}

/// Whether `count`, that of a limit, keeps every row: `ALL` or `NULL`.
fn unlimited(count: &Expression) -> bool {
    match count {
        Expression::Null(_) => true,
        Expression::Column(column) => column.table.is_none() && column.name.name.eq_ignore_ascii_case("all"),
        _ => false,
    }
}

impl From<'_> {
    /// The columns that a `*` over all the sources lists.
    pub fn starred(&self, found: &Queries) -> Heading<Shown> {
        let shown = self.shown.iter().filter(|shown| !found.hides(&shown.seen));
        let sources = self.sources.iter().map(|at| &found.sources[*at]).filter(|source| !source.hidden);
        let all = sources.clone().map(|source| source.columns.all.clone()).find(Result::is_err).unwrap_or(Ok(()));
        let known: Vec<Shown> = shown.cloned().collect();
        let placed = if sources.map(|source| &source.columns).all(Heading::all_placed) { known.len() } else { 0 };
        Heading { known, placed, all }
    }

    /// The columns that a `*` over the source that `parts` names lists, none known where it names none, or one of
    /// several.
    pub fn starred_of(&self, parts: &[Name], found: &Queries) -> Heading<Shown> {
        let sources = self.sources.iter().map(|at| (*at, &found.sources[*at])).filter(|(_, source)| !source.hidden);
        let Some(Ok((at, source))) = found.qualifying(sources, parts) else { return Heading::default() };
        Heading { known: source.shown(at).collect(), placed: source.columns.placed, all: source.columns.all.clone() }
    }
}

impl Source {
    /// The source that the query of `queries` at `step` is, which `parts` name.
    pub fn of(parts: Vec<Name>, queries: &Queries, step: usize) -> Source {
        let columns = queries.all[step].names();
        Source { parts, what: Origins::Query(step), columns, taken: 0, hidden: false }
    }

    /// The columns of this source, the one at `at`, as it shows them.
    pub fn shown(&self, at: usize) -> impl Iterator<Item = Shown> {
        let columns = self.columns.known.iter().enumerate();
        columns.map(move |(column, name)| Shown { name: name.clone(), seen: Seen::Column(at, column) })
    }
}

impl<T> Default for Heading<T> {
    /// None known, and others unknown.
    fn default() -> Heading<T> {
        Heading::of(Vec::new(), Err(None))
    }
}

impl Unmatched {
    /// What a join of `kind` makes of its two sides: whether it pairs the columns that both have; which rows
    /// it keeps without a match; and whether it hides its right side from all but its condition. None for a
    /// kind that no dialect of this build has.
    pub fn of(kind: JoinKind) -> Option<(bool, Unmatched, bool)> {
        use JoinKind as Kind;
        let natural = matches!(kind, Kind::Natural | Kind::NaturalLeft | Kind::NaturalRight | Kind::NaturalFull);
        let hides = matches!(kind, Kind::Semi | Kind::Anti | Kind::LeftSemi | Kind::LeftAnti);
        let kept = match kind {
            Kind::Inner | Kind::Cross | Kind::Implicit | Kind::Straight | Kind::Positional | Kind::Natural => {
                Unmatched::Neither
            }
            Kind::CrossApply | Kind::Lateral => Unmatched::Neither,
            Kind::Left | Kind::LeftLateral | Kind::OuterApply | Kind::AsOf | Kind::AsOfLeft => Unmatched::Left,
            Kind::NaturalLeft | Kind::Semi | Kind::Anti | Kind::LeftSemi | Kind::LeftAnti => Unmatched::Left,
            Kind::Right | Kind::AsOfRight | Kind::NaturalRight => Unmatched::Right,
            Kind::Full | Kind::Outer | Kind::NaturalFull => Unmatched::Both,
            _ => return None,
        };
        Some((natural, kept, hides))
    }
}

impl<T> Heading<T> {
    /// Those that `known` gives, whose places are known where they are `all`.
    pub fn of(known: Vec<T>, all: Result<(), Option<RelationName>>) -> Heading<T> {
        Heading { placed: if all.is_ok() { known.len() } else { 0 }, known, all }
    }

    /// Those that `known` gives, all of them.
    pub fn whole(known: Vec<T>) -> Heading<T> {
        Heading::of(known, Ok(()))
    }

    /// What `make` makes of each of these, but those of which it makes nothing.
    pub fn kept<U>(self, mut make: impl FnMut(T) -> Option<U>) -> Heading<U> {
        let made = self.known.into_iter().enumerate().filter_map(|(at, one)| Some((at < self.placed, make(one)?)));
        let (at_place, known): (Vec<bool>, Vec<U>) = made.unzip();
        Heading { known, placed: at_place.into_iter().filter(|placed| *placed).count(), all: self.all }
    }

    /// Whether some may have a name that is not known.
    pub fn lacks_names<N>(&self) -> bool
    where
        T: Borrow<Option<N>>,
    {
        self.all.is_err() || !self.all_placed() && self.known.iter().any(|name| name.borrow().is_none())
    }

    /// Whether they are all known, each at its place.
    pub fn all_placed(&self) -> bool {
        self.all.is_ok() && self.placed == self.known.len()
    }

    /// These columns, then those of `next`, whose places are known where all of these are.
    pub fn then(mut self, next: Heading<T>) -> Heading<T> {
        self.placed += if self.all_placed() { next.placed } else { 0 };
        self.known.extend(next.known);
        Heading { all: self.all.and(next.all), ..self }
    }

    /// Those of them that stand at their place, the others unknown.
    pub fn in_place(mut self) -> Heading<T> {
        self.all = if self.all_placed() { Ok(()) } else { self.all.and(Err(None)) };
        self.known.truncate(self.placed);
        self
    }
}

impl<T> Heading<(Seen, bool, T)> {
    /// These columns of a `*`, each with the side by which it is listed, a key among them, and whether this is another
    /// than its first one. Where one is, all are sorted by their sources, if the dialect leaves the keys `in_place`,
    /// and else at no known place.
    pub fn moved(mut self, in_place: bool) -> Heading<T> {
        if self.known.iter().any(|(_, moved, _)| *moved) {
            self.placed = if self.all_placed() && in_place { self.placed } else { 0 };
            self.known.sort_by_key(|(side, ..)| side.place());
        }
        self.kept(|(.., column)| Some(column))
    }
}

impl Heading<Output<'_>> {
    /// These columns, but not all known where they are not `told`, or where one has no name.
    pub fn named(self, told: bool) -> Self {
        let named = told && self.known.iter().all(|column| column.name.is_some());
        Heading { all: self.all.and(if named { Ok(()) } else { Err(None) }), ..self }
    }
}

impl Heading<Option<Name>> {
    /// The names, or the relation whose columns are unknown, if it is one.
    pub fn told(self) -> Result<Vec<Option<Name>>, Option<String>> {
        match self.all {
            Ok(()) => Ok(self.known),
            Err(relation) => Err(relation.map(|name| name.to_string())),
        }
    }
}

impl Shown {
    /// Whether it is the column `name` that `side` says, or any of this name where `side` does not say which.
    pub fn is(&self, name: &Name, side: &Seen) -> bool {
        self.name.as_ref() == Some(name) && (*side == Seen::Unknown || *side == self.seen)
    }

    /// This column alone or, for a key that joins merge, each of those that they merge, the left one first.
    pub fn sides(&self) -> Vec<Shown> {
        let Seen::Merged(_, sides) = &self.seen else { return vec![self.clone()] };
        sides.iter().flat_map(|side| Shown { name: self.name.clone(), seen: side.clone() }.sides()).collect()
    }

    /// The output column of a query that lists this one.
    pub fn listed<'t>(&self) -> Output<'t> {
        Output::of(self.name.clone(), Value::Listed(self.seen.clone(), false))
    }
}

impl<'t> Output<'t> {
    /// The output column of the name `name`, if any, that `value` gives.
    pub fn of(name: Option<Name>, value: Value<'t>) -> Output<'t> {
        let alias = if let Value::Item(at, Expression::Alias(_)) = value { Some(at) } else { None };
        Output { name, own: None, alias, value }
    }

    /// The name by which its query itself knows it, if it has one.
    pub fn called(&self) -> Option<&Name> {
        self.own.as_ref().unwrap_or(&self.name).as_ref()
    }

    /// Names it `name` outside its query, as the list after a step does.
    pub fn renamed(&mut self, name: Option<Name>) {
        let own = std::mem::replace(&mut self.name, name);
        self.own.get_or_insert(own);
    }

    /// The output column that `star`, the item at `at` of a select list that `sql` writes, gives for the column
    /// `name`, whose value is `listed`: with the value that its `REPLACE` gives, if any, and the name of its
    /// `RENAME`. Either names it by an alias, as DuckDB reads it.
    pub fn restarred((at, star): (usize, &'t Star), name: Option<Name>, listed: Value<'t>, sql: &Sql) -> Output<'t> {
        let is = |other: &Identifier| name.is_some() && name == sql.name(other);
        let replaced = star.replace.iter().flatten().find(|alias| is(&alias.alias));
        let renamed = star.rename.iter().flatten().find(|(from, _)| is(from)).map(|(_, to)| sql.name(to));
        let alias = (replaced.is_some() || renamed.is_some()).then_some(at);
        let value = replaced.map_or(listed, |alias| Value::Item(at, &alias.this));
        Output { alias, ..Output::of(renamed.unwrap_or(name), value) }
    }

    /// The place, among the columns that `names` names, of the one that a set operation pairs with the one of its
    /// other branch at `at`, named `name`: by its name where it pairs them so, else by its place.
    pub fn beside(names: &[Option<Name>], (at, name): (usize, &Option<Name>), by_name: bool) -> Option<usize> {
        match by_name {
            true => names.iter().position(|other| other == name && name.is_some()),
            false => Some(at).filter(|at| *at < names.len()),
        }
    }

    /// The columns of a set operation of branches whose columns `left` and `right` name, paired by name where
    /// it does so, else by place; those of the second one alone last. The first branch names them.
    pub fn paired(left: &[Option<Name>], right: &[Option<Name>], by_name: bool) -> Vec<Output<'t>> {
        let both = left.iter().enumerate();
        let both = both.map(|one| (one.1.clone(), [Some(one.0), Output::beside(right, one, by_name)]));
        let alone = right.iter().enumerate().filter(|one| Output::beside(left, *one, by_name).is_none());
        let all = both.chain(alone.map(|(at, name)| (name.clone().filter(|_| by_name), [None, Some(at)])));
        all.map(|(name, columns)| Output::of(name, Value::Branches(columns))).collect()
    }
}

impl<'t> Queried<'t> {
    /// The first of its output columns that it knows as `name`.
    pub fn first(&self, name: &Name) -> Option<usize> {
        self.columns.known.iter().position(|column| column.called() == Some(name))
    }

    /// The names of its output columns.
    pub fn names(&self) -> Heading<Option<Name>> {
        let known = self.columns.known.iter().map(|column| column.name.clone()).collect();
        Heading { known, placed: self.columns.placed, all: self.columns.all.clone() }
    }

    /// Those of them that stand at their place, the others unknown, where the query gives `count` columns, if somebody
    /// can tell: all of them where its items are as many, since each gives one at least.
    pub fn names_in_place(&self, count: Option<usize>) -> Heading<Option<Name>> {
        let (names, columns) = (self.names(), &self.columns);
        let items = columns.known.iter().skip(columns.placed).all(|column| matches!(column.value, Value::Item(..)));
        let each = columns.all.is_ok() && items && count == Some(names.known.len());
        if each { Heading::whole(names.known) } else { names.in_place() }
    }

    /// The names of its output columns as a set operation pairs them with those of `other`, if it is read: by name, or
    /// by place, as many as those of `other`; others where an item that stands for several columns does not say theirs.
    pub fn names_beside(&self, other: Option<&Queried>, by_name: bool) -> Heading<Option<Name>> {
        let known = other.map(|other| &other.columns).filter(|columns| columns.all_placed());
        let said = if self.names().lacks_names() { Err(None) } else { Ok(()) };
        let names = if by_name { self.names() } else { self.names_in_place(known.map(|columns| columns.known.len())) };
        Heading { all: names.all.clone().and(said), ..names }
    }
}

impl Seen {
    /// The index of the source of this column, and its own there; none for one that is not known or that a join
    /// merges.
    pub fn place(&self) -> Option<(usize, usize)> {
        if let Seen::Column(source, column) = self { Some((*source, *column)) } else { None }
    }

    /// The index of its source, the first one for a key that joins merge, if it is known.
    pub fn first(&self) -> Option<usize> {
        match self {
            Seen::Column(source, _) => Some(*source),
            Seen::Merged(_, sides) => sides[0].first(),
            Seen::Unknown => None,
        }
    }

    /// What of it the sources at `sees` show, if any.
    pub fn among(&self, sees: &Range<usize>) -> Option<Seen> {
        match self {
            Seen::Column(source, _) => sees.contains(source).then(|| self.clone()),
            Seen::Merged(kept, sides) => match (sides[0].among(sees), sides[1].among(sees)) {
                (Some(left), Some(right)) => Some(Seen::Merged(*kept, Box::new([left, right]))),
                (left, right) => left.or(right),
            },
            Seen::Unknown => None,
        }
    }

    /// Whether it is, or merges, a column that `other` is or merges.
    pub fn meets(&self, other: &Seen) -> bool {
        match (self, other) {
            (Seen::Merged(_, sides), _) => sides.iter().any(|side| side.meets(other)),
            (_, Seen::Merged(_, sides)) => sides.iter().any(|side| self.meets(side)),
            (Seen::Column(..), _) => self == other,
            (Seen::Unknown, _) => false,
        }
    }
}
