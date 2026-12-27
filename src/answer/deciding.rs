// SPDX-License-Identifier: EUPL-1.2
//! What decides the rows of a query.

use std::collections::HashSet;

use polyglot_sql::expressions::{Expression, GroupBy, Literal, Select, Where};
use polyglot_sql::is_aggregate;

use crate::answer::uses::followed;
use crate::answer::{GapReason, Kind, Missed, Use, Used, Uses};
use crate::engine::query::{Body, Condition, Seen, Stand, Value};
use crate::engine::steps::{ClauseHead, ClauseUse};

/// What decides the rows of a query: a clause; or its sources, whose rows it reads, no clause.
pub struct Deciding {
    pub clause: Option<ClauseUse>,
    pub uses: Vec<Use>,
}

/// The functions of a `GROUP BY` that list its keys, as the parser names them.
const GROUPING: [&str; 3] = ["ROLLUP", "CUBE", "GROUPING SETS"];

impl<'t> Uses<'_, 't> {
    /// What decides the rows of the query at `at`: each of its clauses that does; the rows of what it
    /// reads; and what is unknown, where it keeps some rows of a step that another order may decide.
    pub fn deciding(&mut self, at: usize) -> Vec<Deciding> {
        let query = &self.queries.all[at];
        let mut deciding: Vec<Deciding> = query.from.joins.iter().flat_map(|join| self.joined(at, join)).collect();
        match &query.body {
            Body::Select(select) => deciding.extend(self.clauses(at, select)),
            Body::Function(name, nodes) => deciding.extend(self.arguments(at, name.as_deref(), nodes)),
            Body::Pivot(grouping, listed) => {
                let mut clause = self.clause(&Stand::of(at, false), query.clause, listed.iter().copied());
                grouping.iter().for_each(|seen| self.seen(seen, Kind::Rows, &mut clause.uses));
                deciding.push(clause);
            }
            Body::Set { filters: Some(word), branches, .. } => deciding.push(self.filtering(word, branches[1])),
            Body::Set { .. } | Body::Plain | Body::Unread => {}
        }
        deciding.extend(self.kept(at));
        deciding.push(self.sources(at));
        deciding
    }

    /// The columns of the query at `branch`, the second branch of the set operation `word`, an `INTERSECT` or an
    /// `EXCEPT`, which decide the rows of the first one.
    pub fn filtering(&self, word: &'static str, branch: usize) -> Deciding {
        let mut first = branch;
        while let Body::Set { branches, .. } = &self.queries.all[first].body {
            first = branches[0];
        }
        let clause = ClauseUse { path: self.queries.all[first].path.clone(), head: word.into() };
        Deciding { clause: Some(clause), uses: self.all_columns(branch, Kind::Rows).collect() }
    }

    /// The rows of what the query at `at` reads, which are its own; and what is unknown, where it keeps some
    /// of them alone, and a step gives them in an order that nothing else reads.
    pub fn sources(&mut self, at: usize) -> Deciding {
        let inputs = self.queries.inputs(at);
        let mut uses: Vec<Use> = inputs.iter().map(|query| Use::rows(*query)).collect();
        let limited = self.queries.tails(at).iter().any(|tail| tail.limited);
        if limited && inputs.into_iter().any(|query| self.ordered(query)) {
            uses.push(self.order_missed(Kind::Rows));
        }
        Deciding { clause: None, uses }
    }

    /// The clause `head` of the query at `at`, which reads `nodes`, that stand at `stand`.
    fn clause(
        &mut self,
        stand: &Stand,
        head: impl Into<ClauseHead>,
        nodes: impl IntoIterator<Item = &'t Expression>,
    ) -> Deciding {
        let mut uses = Vec::new();
        nodes.into_iter().for_each(|node| self.read(stand, node, Kind::Rows, &mut uses));
        let path = self.queries.all[stand.query].path.clone();
        Deciding { clause: Some(ClauseUse { path, head: head.into() }), uses }
    }

    /// Where a clause of the query at `at` stands, which reads its aliases where the dialect lets it.
    pub fn stand(&self, at: usize) -> Stand {
        Stand::of(at, self.sql.dialect.reads_aliases())
    }

    /// What decides the rows of the function `name`, or of a walk into a value without one, that the query at
    /// `at` is: `nodes`, its arguments; and what is unknown, where it may read more than these.
    pub fn arguments(&mut self, at: usize, name: Option<&str>, nodes: &[&'t Expression]) -> Vec<Deciding> {
        let read = self.clause(&Stand::of(at, false), self.queries.all[at].clause, nodes.iter().copied());
        let unread = name.filter(|name| !followed(name)).map(|name| {
            let detail = "a table function, which the tool does not read".to_string();
            let missed = Missed::of(GapReason::UnattributedUse, detail);
            let missed = Missed { relation: Some(name.to_string()), whole: true, ..missed };
            Deciding { clause: None, uses: vec![self.missed(Kind::Rows, missed)] }
        });
        std::iter::once(read).chain(unread).collect()
    }

    /// The conditions of `joined`, a join of the query at `at`: its `ON`, and the keys that it pairs, each
    /// read on both sides.
    pub fn joined(&mut self, at: usize, joined: &Condition<'t>) -> Vec<Deciding> {
        let stand = joined.stand(at, self.sql.dialect.reads_aliases());
        let nearest = joined.join.nearest.iter().flat_map(|nearest| [&nearest.count, &nearest.metric]);
        let on = self.clause(&stand, joined.clause.condition("ON"), &joined.join.on);
        let own = self.clause(&stand, joined.clause, joined.join.match_condition.iter().chain(nearest));
        let using = if joined.join.using.is_empty() { joined.clause } else { joined.clause.condition("USING") };
        let mut keys = self.clause(&stand, using, []);
        for key in &joined.keys {
            key.sides.iter().for_each(|side| self.seen(side, Kind::Rows, &mut keys.uses));
            if let Some(detail) = key.missing.clone() {
                let missed = Missed { whole: true, ..Missed::of(GapReason::UnresolvedReference, detail) };
                keys.uses.push(self.missed(Kind::Rows, missed));
            }
        }
        if !joined.join.using.is_empty() {
            self.named.extend(keys.uses.iter().map(|used| used.read));
        }
        vec![on, own, keys]
    }

    /// The clauses of `select`, the query at `at`, that decide its rows, but for its joins, its order and its
    /// limit, each with what it reads.
    pub fn clauses(&mut self, at: usize, select: &'t Select) -> Vec<Deciding> {
        // Each field is named, so that one that a version of polyglot-sql adds is read before it compiles.
        let Select {
            where_clause,
            group_by,
            having,
            qualify,
            distinct,
            distinct_on,
            connect,
            prewhere,
            limit_by,
            exclude,
            vertica,
            settings,
            expressions,
            // What Write reads: the sources and the steps.
            from: _,
            joins: _,
            lateral_views: _,
            with: _,
            into: _,
            kind: _,
            // What `Uses::tails` and `Uses::windows` read.
            order_by: _,
            distribute_by: _,
            cluster_by: _,
            sort_by: _,
            limit: _,
            offset: _,
            fetch: _,
            top: _,
            windows: _,
            // What bears on no value and on no choice of rows by a column.
            sample: _,
            format: _,
            hint: _,
            locks: _,
            for_xml: _,
            for_json: _,
            result_serialization: _,
            query_collation: _,
            query_hints: _,
            total_rowcount: _,
            source_dialect: _,
            leading_comments: _,
            post_select_comments: _,
            operation_modifiers: _,
            qualify_after_window: _,
            option: _,
        } = select;
        let unknown = [
            (prewhere.is_some(), "prewhere"),
            (limit_by.is_some(), "limit by"),
            (exclude.is_some(), "exclude"),
            (vertica.is_some(), "vertica"),
            (settings.is_some(), "settings"),
        ];
        self.unknown.extend(unknown.into_iter().filter(|(stands, _)| *stands).map(|(_, form)| form));
        let stand = self.stand(at);
        let grouped = Some(self.grouping(at, group_by.as_ref()));
        let mut found = self.conditions(&stand, where_clause.as_ref());
        found.extend([
            self.clause(&Stand { grouped, ..stand.clone() }, "HAVING", having.iter().map(|held| &held.this)),
            self.clause(&stand, "QUALIFY", qualify.iter().map(|held| &held.this)),
            self.clause(&stand, "CONNECT BY", connect.iter().flat_map(|held| held.start.iter().chain([&held.connect]))),
            self.repeating(at, expressions),
        ]);
        let mut kept = self.clause(&stand, "DISTINCT ON", []);
        distinct_on.iter().flatten().for_each(|key| self.key(&stand, key, true, Kind::Rows, &mut kept.uses));
        found.push(kept);
        if *distinct && distinct_on.is_none() {
            found.push(self.listed(at, (0..self.columns[at].len()).collect()));
        }
        if let Some(group) = group_by {
            found.extend(self.grouped(at, group));
        }
        found
    }

    /// The `WHERE` at `stand` that `condition` is; or, of a tuple, as Write makes for an action of a `MERGE`, the
    /// conditions of each `WHEN` up to its own.
    pub fn conditions(&mut self, stand: &Stand, condition: Option<&'t Where>) -> Vec<Deciding> {
        let when = |at: usize| ClauseHead { words: "WHEN", at: Some(at), holds: false };
        match condition.map(|held| &held.this) {
            Some(Expression::Tuple(held)) => {
                held.expressions.iter().enumerate().map(|(at, held)| self.clause(stand, when(at), [held])).collect()
            }
            held => vec![self.clause(stand, "WHERE", held)],
        }
    }

    /// What decides the rows of the query at `at` among `items`, its select list: what the functions read that
    /// give a row for each element of it.
    pub fn repeating(&mut self, at: usize, items: &'t [Expression]) -> Deciding {
        let held = items.iter().flat_map(|item| self.queries.outside(item, |_| false));
        let calls: Vec<&Expression> = held.filter(|node| self.sql.repeats_rows(node)).collect();
        self.clause(&Stand::of(at, false), "SELECT", calls)
    }

    /// The list of the output columns of the query at `at`, as a clause that reads those of `columns`.
    pub fn listed(&mut self, at: usize, columns: Vec<usize>) -> Deciding {
        let mut listed = self.clause(&Stand::of(at, false), "SELECT", []);
        columns.into_iter().for_each(|column| self.output(at, column, Kind::Rows, &mut listed.uses));
        listed
    }

    /// The keys of `group`, by which the query at `at` groups its rows; and its columns that are no aggregate,
    /// for an `ALL`, which stands alone.
    pub fn grouped(&mut self, at: usize, group: &'t GroupBy) -> Vec<Deciding> {
        let stand = Stand::of(at, self.sql.dialect.groups_by_aliases());
        let mut grouped = self.clause(&stand, "GROUP BY", []);
        let keys = keys(group);
        // Before keys, as PostgreSQL and T-SQL write it, `ALL` only says which of their groups are kept.
        let all = keys.is_empty() && group.all == Some(true) || keys.iter().any(|key| is_all(key));
        if !all {
            keys.into_iter().for_each(|key| self.key(&stand, key, false, Kind::Rows, &mut grouped.uses));
        }
        let mut found = vec![grouped];
        if all {
            let columns = (0..self.columns[at].len()).filter(|column| !self.aggregates(at, *column));
            found.push(self.listed(at, columns.collect()));
        }
        found
    }

    /// The columns of the sources of the query at `at` that the keys of `group` are or hold, those that a number
    /// says among them.
    pub fn grouping(&self, at: usize, group: Option<&'t GroupBy>) -> Vec<Seen> {
        let keys = group.into_iter().flat_map(keys);
        let said = keys.map(|key| self.placed(at, key, false).and_then(|column| self.item(at, column)).unwrap_or(key));
        self.queries.columns_named(at, &said.collect::<Vec<_>>(), self.sql)
    }

    /// The item of the select list of the query at `at` that gives its output column at `column`, if one does.
    pub fn item(&self, at: usize, column: usize) -> Option<&'t Expression> {
        match self.queries.all[at].columns.known.get(column)?.value {
            Value::Item(_, item) => Some(item),
            _ => None,
        }
    }

    /// Whether the output column at `column` of the query at `at` holds an aggregate or a window, by which no
    /// `GROUP BY ALL` groups.
    pub fn aggregates(&self, at: usize, column: usize) -> bool {
        let mut held = self.item(at, column).into_iter().flat_map(|item| self.queries.outside(item, |_| false));
        held.any(|node| is_aggregate(node) || matches!(node, Expression::WindowFunction(_)))
    }

    /// Adds to `uses` what `key`, by which a query groups or orders its rows, at `stand`, reads with `kind`: every
    /// output column, for an `ALL`; the one that it says, as [`Uses::placed`] finds it; else what the
    /// expression reads.
    pub fn key(&mut self, stand: &Stand, key: &'t Expression, first: bool, kind: Kind, uses: &mut Vec<Use>) {
        let columns = match self.placed(stand.query, key, first) {
            Some(column) => {
                let first = if matches!(key, Expression::Literal(_)) { 0 } else { column };
                self.named.extend((first..=column).map(|column| Used::Column(stand.query, column)));
                column..column + 1
            }
            None if self.unplaced(stand.query, key) => {
                let missed = self.missed(kind, Missed::starred(None));
                return uses.push(missed);
            }
            None if is_all(key) => 0..self.columns[stand.query].len(),
            None => return self.read(stand, key, kind, uses),
        };
        columns.for_each(|column| self.output(stand.query, column, kind, uses));
    }

    /// The output column of the query at `query` that `key`, one of its `GROUP BY`, `ORDER BY` or `DISTINCT ON`, says
    /// by its number or, where the name of one comes `first`, by its name: the last one that has it for its alias, as
    /// DuckDB reads it, else the first one that has it, as DuckDB reads it after a set operation.
    pub fn placed(&self, query: usize, key: &Expression, first: bool) -> Option<usize> {
        if let Expression::Literal(literal) = key {
            let Literal::Number(number) = &**literal else { return None };
            let at = number.parse::<usize>().ok()?.checked_sub(1)?;
            return Some(at).filter(|at| *at < self.queries.all[query].columns.placed);
        }
        let name = self.sql.path(key).filter(|parts| first && parts.len() == 1)?.pop()?;
        self.queries.alias(&Stand::of(query, true), &name).or_else(|| self.queries.all[query].first(&name))
    }

    /// Whether `key`, that of a query whose output columns are the ones of the query at `query`, is the number of one
    /// of these that nobody can tell, since others are unknown.
    pub fn unplaced(&self, query: usize, key: &Expression) -> bool {
        let number = matches!(key, Expression::Literal(literal) if matches!(**literal, Literal::Number(_)));
        number && !self.queries.all[query].columns.ordered() && self.placed(query, key, true).is_none()
    }

    /// What decides which rows of the query at `at` are kept, where its end, or that of parentheses around
    /// it, keeps some alone: the order in which they come there, the last one written before; what counts
    /// them; and what is unknown, where that order takes the place of another, which may decide between
    /// equal rows.
    fn kept(&mut self, at: usize) -> Vec<Deciding> {
        let (mut order, mut keys, mut found) = ("", Vec::new(), Vec::new());
        let (mut unread, mut replaced) = (false, false);
        let stand = self.stand(at);
        for tail in self.queries.tails(at) {
            if !tail.keys.is_empty() {
                (order, keys, replaced, unread) = (tail.order, tail.keys, replaced || unread, true);
            }
            if tail.limited {
                if replaced {
                    found.push(Deciding { clause: None, uses: vec![self.order_missed(Kind::Rows)] });
                }
                (replaced, unread) = (false, false);
                let mut ordered = self.clause(&stand, order, []);
                keys.iter().for_each(|key| self.key(&stand, key, true, Kind::Rows, &mut ordered.uses));
                found.push(ordered);
                found.extend(tail.counts.into_iter().map(|(word, count)| self.clause(&stand, word, [count])));
            }
        }
        found
    }

    /// Whether the rows of the query at `at` come in an order that no limit of its own reads: that of an
    /// end after which none keeps some alone, or that in which the rows of a step come to it, through
    /// queries that keep them all.
    pub fn ordered(&self, at: usize) -> bool {
        let (mut pending, mut seen) = (vec![at], HashSet::new());
        while let Some(query) = pending.pop() {
            if !seen.insert(query) {
                continue;
            }
            let tails = self.queries.tails(query);
            let after = tails.iter().rposition(|tail| tail.limited).map_or(0, |last| last + 1);
            if tails[after..].iter().any(|tail| !tail.keys.is_empty()) {
                return true;
            }
            if after == 0 {
                pending.extend(self.queries.inputs(query));
            }
        }
        false
    }

    /// The use with `kind` of an order that may decide which rows a query keeps, or how it numbers them.
    pub fn order_missed(&mut self, kind: Kind) -> Use {
        let detail = "the order of a step may decide which of its rows are kept".to_string();
        self.missed(kind, Missed { whole: true, ..Missed::of(GapReason::UnattributedUse, detail) })
    }
}

/// The keys of `group`, those in the lists of a `ROLLUP`, of a `CUBE` or of `GROUPING SETS` among them.
fn keys(group: &GroupBy) -> Vec<&Expression> {
    let (mut pending, mut keys): (Vec<&Expression>, _) = (group.expressions.iter().collect(), Vec::new());
    while let Some(key) = pending.pop() {
        match key {
            Expression::Tuple(list) => pending.extend(&list.expressions),
            Expression::Function(sets) if GROUPING.contains(&&*sets.name) => pending.extend(&sets.args),
            _ => keys.push(key),
        }
    }
    keys
}

/// Whether `key`, of a `GROUP BY` or an `ORDER BY`, is the word `ALL`.
fn is_all(key: &Expression) -> bool {
    matches!(key, Expression::Var(var) if var.this.eq_ignore_ascii_case("all"))
}
