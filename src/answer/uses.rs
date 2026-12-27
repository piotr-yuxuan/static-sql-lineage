// SPDX-License-Identifier: EUPL-1.2
//! What each column of a query reads, and with which kind.

use std::collections::{HashMap, HashSet};
use std::fmt::Display;

use polyglot_sql::expressions::{Expression, NamedWindow, Over, Star, WindowFrameBound, WindowFunction};
use polyglot_sql::is_aggregate;
use polyglot_sql::traversal::ExpressionWalk;

use crate::answer::{Deciding, Gap, GapReason, Kind, Reached};
use crate::engine::query::{Body, Heading, Named, Origins, Queries, Seen, Source, Stand, Value};
use crate::engine::sql::{Chosen, Sql};
use crate::engine::workaround;
use crate::shared::end::End;
use crate::shared::name::Name;
use crate::shared::text::unrepeated;

/// What is read, and with which kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Use {
    pub kind: Kind,
    pub read: Used,
}

/// What a column or a clause of a query reads: a column of a query, by their indices; the rows of a
/// query; the order in which these come; a column of a relation, by its index among [`Uses::ends`]; or
/// what is unknown, by its index among [`Uses::gaps`], which is read as the others are, so that a gap
/// reaches each column that an edge would have reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Used {
    Column(usize, usize),
    Rows(usize),
    Order(usize),
    End(usize),
    Gap(usize),
}

impl Use {
    /// The rows of the query at `query`, read as what decides the rows of another.
    pub fn rows(query: usize) -> Use {
        Use { kind: Kind::Rows, read: Used::Rows(query) }
    }

    /// This use, by what is itself read with `kind`: with the last of the two kinds.
    pub fn after(&self, kind: Kind) -> Use {
        Use { kind: kind.max(self.kind), read: self.read }
    }
}

impl Used {
    /// The query whose column this is, if it is one.
    pub fn query(&self) -> Option<usize> {
        if let Used::Column(query, _) = self { Some(*query) } else { None }
    }
}

/// What is unknown: the reason of its gap, what it names, a function, if anything, and its detail; and
/// whether the gap is told of the whole write, rather than of each column that it reaches.
pub struct Missed {
    pub reason: GapReason,
    pub relation: Option<String>,
    pub detail: String,
    pub whole: bool,
}

/// The functions that give rows and whose columns are all computed from their arguments, whatever the
/// product that has them; any other may read what its call does not say.
const FOLLOWED: [&str; 16] = [
    "explode",
    "explode_outer",
    "flatten",
    "generator",
    "inline",
    "inline_outer",
    "json_tuple",
    "parse_url_tuple",
    "posexplode",
    "posexplode_outer",
    "split_to_table",
    "stack",
    "strtok_split_to_table",
    "unnest",
    "variant_explode",
    "variant_explode_outer",
];

/// What each query of a tree reads: for each query, what each of its output columns reads by its value;
/// and what decides its rows. The rows of a query are read by each of its columns, and the columns of
/// its sources with their rows, which is said once, by its rows. For each query whose rows another
/// keeps in part, or numbers, as they come: what orders them. With the columns of relations, and
/// what is unknown, that these read; the forms that their reading does not know; and why the write is
/// refused, if it is.
pub struct Uses<'q, 't> {
    pub queries: &'q Queries<'t>,
    pub sql: &'q Sql<'t>,
    pub columns: Vec<Vec<Vec<Use>>>,
    pub rows: Vec<Vec<Deciding>>,
    pub orders: Vec<Vec<Deciding>>,
    pub ends: Vec<End>,
    pub gaps: Vec<Missed>,
    pub unknown: Vec<&'static str>,
    pub refused: Option<String>,
    /// What the names in the text mean: columns of queries and of relations.
    pub named: HashSet<Used>,
    /// The queries whose order something reads, not read yet.
    pub heeded: Vec<usize>,
    /// The queries of which an `EXISTS` reads whether they have a row, however many are alike.
    pub existing: HashSet<usize>,
    /// The index of each of the ends.
    known: HashMap<End, usize>,
    /// The parameters of the functions around the expression that is read, as `x` in `x -> x + 1`.
    parameters: Vec<Name>,
}

impl<'q, 't> Uses<'q, 't> {
    /// What `queries`, those of a tree parsed from `sql`, read.
    pub fn of(queries: &'q Queries<'t>, sql: &'q Sql<'t>) -> Uses<'q, 't> {
        let mut uses = Uses {
            queries,
            sql,
            columns: Vec::new(),
            rows: Vec::new(),
            orders: Vec::new(),
            ends: Vec::new(),
            gaps: Vec::new(),
            unknown: Vec::new(),
            refused: None,
            named: HashSet::new(),
            heeded: Vec::new(),
            existing: HashSet::new(),
            known: HashMap::new(),
            parameters: Vec::new(),
        };
        for at in 0..queries.all.len() {
            uses.values(at);
            let rows = uses.deciding(at);
            uses.rows.push(rows);
            uses.unread(at);
        }
        uses.heed();
        uses.listed_by_place();
        uses.paired_by_place();
        uses
    }

    /// What decides the rows, or their order, that `read` is; nothing for any other.
    pub fn decided(&self, read: Used) -> &[Deciding] {
        match read {
            Used::Rows(query) => &self.rows[query],
            Used::Order(query) => &self.orders[query],
            Used::Column(..) | Used::End(_) | Used::Gap(_) => &[],
        }
    }

    /// The name of the column at `column` of the query at `query`, if it has one.
    pub fn named(&self, query: usize, column: usize) -> Option<Name> {
        self.queries.all[query].columns.known.get(column)?.name.clone()
    }

    /// Of what an output column reaches, `values` by its value and `rows` by its rows: the ends, by their
    /// index, each with the kind that is told, `derive` before `copy`, and a value before `rows`; and
    /// what is unknown.
    pub fn met(&self, values: &Reached, rows: &Reached) -> (Vec<(usize, Kind)>, Vec<&Missed>) {
        let (mut ends, mut unknown) = (Vec::new(), Vec::new());
        for (read, kinds) in values.iter().chain(rows.iter().filter(|(read, _)| !values.contains_key(read))) {
            let kind = [Kind::Derive, Kind::Copy].into_iter().find(|kind| kinds.contains(kind)).unwrap_or(Kind::Rows);
            match read {
                Used::End(end) => ends.push((*end, kind)),
                Used::Gap(gap) => unknown.push(&self.gaps[*gap]),
                Used::Column(..) | Used::Rows(_) | Used::Order(_) => {}
            }
        }
        (ends, unknown)
    }

    /// Adds what each output column of the query at `at` reads by its value; where one value is made of its
    /// rows, with the keys of their order, of which it is computed too.
    pub fn values(&mut self, at: usize) {
        let queries = self.queries;
        let kind = if queries.collects(at) { Kind::Derive } else { Kind::Copy };
        self.columns.push(Vec::new());
        for column in &queries.all[at].columns.known {
            let mut uses = Vec::new();
            self.valued(&self.stand(at), &column.value, kind, &mut uses);
            self.columns[at].push(unrepeated(uses).collect());
        }
        if queries.collects(at) {
            let ordered = self.ordering(at, kind);
            self.columns[at].iter_mut().for_each(|uses| uses.extend(&ordered));
        }
    }

    /// What the keys of the orders of the query at `at`, and of the parentheses around it, read with `kind`.
    pub fn ordering(&mut self, at: usize, kind: Kind) -> Vec<Use> {
        let (stand, mut uses) = (self.stand(at), Vec::new());
        let keys = self.queries.tails(at).into_iter().flat_map(|tail| tail.keys);
        keys.for_each(|key| self.key(&stand, key, true, kind, &mut uses));
        uses
    }

    /// Adds to `uses` what `value`, that of a column of the query of `stand`, or of one that a `*` lists there,
    /// reads, where it is taken with `kind`.
    pub fn valued(&mut self, stand: &Stand, value: &Value<'t>, kind: Kind, uses: &mut Vec<Use>) {
        match value {
            Value::Item(item, node) => self.read(&stand.in_item(*item), node, kind, uses),
            Value::Listed(seen, part) => self.seen(seen, if *part { kind.max(Kind::Derive) } else { kind }, uses),
            Value::Branches(columns) => self.branches(stand.query, columns, uses),
            Value::Each(nodes) => self.given(stand, nodes, kind, uses),
            Value::Computed(nodes) => self.given(stand, nodes, kind.max(Kind::Derive), uses),
        }
    }

    /// Adds to `uses` what a column of the set operation at `at` reads, `columns` being those of its
    /// branches: that of each, but of the first one alone where the second only decides which rows stay; and
    /// what is unknown, where the columns of a branch are.
    pub fn branches(&mut self, at: usize, columns: &[Option<usize>; 2], uses: &mut Vec<Use>) {
        let queries = self.queries;
        let Body::Set { filters, branches, .. } = &queries.all[at].body else { return };
        let given = if *filters { 1 } else { 2 };
        for (branch, column) in branches.iter().zip(columns).take(given) {
            uses.extend(column.map(|column| Use { kind: Kind::Copy, read: Used::Column(*branch, column) }));
        }
        let unknown = |branch: &usize| {
            let columns = &queries.all[*branch].columns;
            !matches!(columns.all, Err(Some(_))) && !columns.ordered()
        };
        if branches.iter().zip(columns).any(|(branch, column)| column.is_none() && unknown(branch)) {
            uses.push(self.missed(Kind::Copy, Missed::starred(None)));
        }
    }

    /// Adds to `uses` what `nodes`, at `stand`, give with `kind` to a column of a list of `VALUES`, of a
    /// pivot or of a function; and what is unknown, where the function is not followed, whose arguments then
    /// only decide its rows.
    pub fn given(&mut self, stand: &Stand, nodes: &[&'t Expression], kind: Kind, uses: &mut Vec<Use>) {
        let name = match &self.queries.all[stand.query].body {
            Body::Function(Some(name), _) if !followed(name) => Some(name),
            _ => None,
        };
        let read = if name.is_some() { Kind::Rows } else { kind };
        nodes.iter().for_each(|node| self.read(stand, node, read, uses));
        if let Some(name) = name {
            let detail = format!("a column of {name}, which the tool does not read");
            uses.push(self.missed(kind, Missed::of(GapReason::UnresolvedReference, detail)));
        }
    }

    /// Adds to `uses` what `node`, an expression that stands at `stand`, reads, where its value is taken
    /// with `kind`: a column as it is, through its alias and its parentheses; a query by its columns, and by
    /// its rows; and what any other expression holds, of which it is computed.
    pub fn read(&mut self, stand: &Stand, node: &'t Expression, kind: Kind, uses: &mut Vec<Use>) {
        if let Some(query) = self.queries.at(node) {
            return self.whole(query, kind, uses);
        }
        match node {
            Expression::Alias(alias) => self.read(stand, &alias.this, kind, uses),
            Expression::Paren(paren) => self.read(stand, &paren.this, kind, uses),
            Expression::Annotated(annotated) => self.read(stand, &annotated.this, kind, uses),
            _ if self.sql.names(node) => self.name(stand, node, kind, uses),
            _ if self.said(stand, node, kind, uses) => {}
            _ => self.computed(stand, node, kind.max(Kind::Derive), uses),
        }
    }

    /// Adds to `uses` what the query at `query`, a value or what one is compared with, reads with `kind`: its rows, and
    /// its columns, none of which it can lose, since what is around it counts them.
    pub fn whole(&mut self, query: usize, kind: Kind, uses: &mut Vec<Use>) {
        self.named.extend(self.every(query));
        uses.extend(self.all_columns(query, kind));
        uses.push(Use::rows(query));
    }

    /// Adds to `uses` what `node`, at `stand`, reads with `kind`, whose value is computed: by its own rule, or
    /// else by all that it holds.
    pub fn computed(&mut self, stand: &Stand, node: &'t Expression, kind: Kind, uses: &mut Vec<Use>) {
        match node {
            Expression::Exists(exists) => self.exists(&exists.this, uses),
            Expression::Star(star) => self.star(stand, star, kind, uses),
            Expression::WindowFunction(window) => self.window(stand, (node, window), kind, uses),
            Expression::Command(_) | Expression::Raw(_) => self.unknown.push(node.variant_name()),
            Expression::OnConflict(_) => self
                .unknown
                .push("an INSERT that does not name the columns by which it finds a conflict, or that it sets"),
            _ if self.worded(stand, node, kind, uses) || self.bound(stand, node, kind, uses) => {}
            _ => self.within(stand, node, kind, uses),
        }
    }

    /// Adds to `uses` what `node`, at `stand`, reads with `kind`, where it stands for columns otherwise than by
    /// their names: those that a value in it chooses, or the one that has the word that it is for its name; and
    /// whether it does.
    pub fn said(&mut self, stand: &Stand, node: &'t Expression, kind: Kind, uses: &mut Vec<Use>) -> bool {
        if let Some(chosen) = self.sql.chosen(node) {
            self.chosen(stand, chosen, kind, uses);
            return true;
        }
        let Some(word) = self.sql.word(node) else { return false };
        let named = self.queries.named(stand, std::slice::from_ref(&word));
        let found = matches!(named, Named::Column(..) | Named::Alias(..));
        if found {
            self.meant(named, &[word], kind, uses);
        }
        found
    }

    /// Adds to `uses` what `node`, at `stand`, holds, read with `kind`.
    pub fn within(&mut self, stand: &Stand, node: &'t Expression, kind: Kind, uses: &mut Vec<Use>) {
        // In an aggregate, no alias comes before a column.
        let grouped = stand.grouped.clone().filter(|_| !is_aggregate(node));
        let stand = Stand { grouped, ..stand.clone() };
        self.held(&stand, node).into_iter().for_each(|child| self.read(&stand, child, kind, uses));
    }

    /// What `node`, at `stand`, holds, but what is no column there: what [`Sql::arguments`] leaves out of those of
    /// a function; the bare key of a struct, as in `{k: a}`; the name of a sequence; and the schema of a function.
    pub fn held(&self, stand: &Stand, node: &'t Expression) -> Vec<&'t Expression> {
        match node {
            Expression::Function(call) => self.sql.arguments(call).iter().collect(),
            Expression::MapFunc(map) if map.curly_brace_syntax && !map.with_map_keyword => {
                let keys = map.keys.iter().filter(|key| !matches!(key, Expression::Column(_)));
                keys.chain(&map.values).collect()
            }
            Expression::NextValueFor(next) => next.order.as_deref().into_iter().collect(),
            Expression::MethodCall(call) if self.schema(stand, &call.this) => call.args.iter().collect(),
            _ => node.children(),
        }
    }

    /// Whether `node`, what stands at `stand` before the name of a function, is the name of its schema: a name
    /// that is no column there, nor may be one of a source whose columns are unknown with nothing told of it.
    pub fn schema(&self, stand: &Stand, node: &Expression) -> bool {
        let Some(parts) = self.sql.path(node).filter(|_| self.sql.names(node)) else { return false };
        if matches!(self.queries.named(stand, &parts), Named::Column(..) | Named::Alias(..)) {
            return false;
        }
        let mut seen = self.queries.around(stand).flat_map(|around| self.queries.seen_at(around));
        let told = |source: &Source| matches!(source.columns.all, Err(Some(_))) || self.queries.gives_rows(source);
        !seen.any(|(_, source)| source.columns.lacks_names() && !told(source))
    }

    /// Adds to `uses` what `chosen`, the columns that a value at `stand` chooses, reads with `kind`; and what is
    /// unknown, where it does not say which they are.
    pub fn chosen(&mut self, stand: &Stand, chosen: Chosen<'t>, kind: Kind, uses: &mut Vec<Use>) {
        let missed = match chosen {
            Chosen::Star(star) => return self.star(stand, star, kind, uses),
            Chosen::Named(names) => return names.iter().for_each(|parts| self.parts(stand, parts, kind, uses)),
            Chosen::Matched => {
                let detail = "a pattern chooses the columns that are read".to_string();
                Missed { whole: true, ..Missed::of(GapReason::UnattributedUse, detail) }
            }
            Chosen::Untold => {
                let detail = "a value or a table's definition says which column it is".to_string();
                Missed::of(GapReason::UnresolvedReference, detail)
            }
        };
        uses.push(self.missed(kind, missed));
    }

    /// Adds to `uses` what `node`, at `stand`, reads with `kind`, where it holds names that the parser keeps
    /// as words; and whether it is such a form.
    pub fn worded(&mut self, stand: &Stand, node: &'t Expression, kind: Kind, uses: &mut Vec<Use>) -> bool {
        let known = [workaround::worded, workaround::absolute, workaround::arrowed, workaround::indexed];
        let found = known.into_iter().find_map(|held| held(node, self.sql));
        let Some((names, others)) = found else { return false };
        others.into_iter().for_each(|other| self.read(stand, other, kind, uses));
        for name in names {
            match name {
                Some(parts) => self.parts(stand, &parts, kind, uses),
                None => self.unknown.push("a word in the place of a name"),
            }
        }
        true
    }

    /// Adds to `uses` what `node`, at `stand`, reads with `kind`, where it names parameters that only a part
    /// of it may read, as `x` in `x -> x + 1`; and whether it is such a form.
    pub fn bound(&mut self, stand: &Stand, node: &'t Expression, kind: Kind, uses: &mut Vec<Use>) -> bool {
        let around = self.parameters.len();
        let within: Vec<&Expression> = match node {
            Expression::Lambda(lambda) => {
                self.parameters.extend(lambda.parameters.iter().filter_map(|named| self.sql.name(named)));
                vec![&lambda.body]
            }
            // DuckDB's `[x + 1 for x in a if x > 0]`, whose iterator alone reads no parameter.
            Expression::Comprehension(list) => {
                list.iterator.iter().for_each(|from| self.read(stand, from, kind, uses));
                let named =
                    self.queries.names_in(&list.expression, self.sql).into_iter().chain(list.position.as_deref());
                self.parameters.extend(named.filter_map(|named| self.sql.path(named)).flatten());
                std::iter::once(&*list.this).chain(list.condition.as_deref()).collect()
            }
            _ => return false,
        };
        within.into_iter().for_each(|node| self.read(stand, node, kind, uses));
        self.parameters.truncate(around);
        true
    }

    /// Adds to `uses` what `node`, the call at `stand` of a function over a window, `window`, reads with
    /// `kind`: what it holds and the windows that it names; and, where it numbers the rows as they come, the
    /// order in which they do.
    pub fn window(
        &mut self,
        stand: &Stand,
        (node, window): (&'t Expression, &'t WindowFunction),
        kind: Kind,
        uses: &mut Vec<Use>,
    ) {
        let own = node.children().into_iter();
        own.chain(self.window_keys(stand, &window.over)).for_each(|child| self.read(stand, child, kind, uses));
        let unordered = matches!(window.this, Expression::RowNumber(_)) && !self.orders(stand, &window.over);
        if unordered {
            uses.extend(self.coming(stand.query, kind));
        }
    }

    /// Every output column of the query at `query`.
    pub fn every(&self, query: usize) -> impl Iterator<Item = Used> + use<> {
        (0..self.queries.all[query].columns.known.len()).map(move |column| Used::Column(query, column))
    }

    /// Every column of the query at `query`, each read with `kind`.
    pub fn all_columns(&self, query: usize, kind: Kind) -> impl Iterator<Item = Use> + use<> {
        self.every(query).map(move |read| Use { kind, read })
    }

    /// Adds to `uses` what `node`, the query of an `EXISTS`, reads: its rows. A `UNION` that it is, or that is a
    /// branch of one, has some whether it keeps those that are alike or not, unless its end counts them; what decides
    /// its rows is read after this one, as that of any query is after what holds it.
    fn exists(&mut self, node: &Expression, uses: &mut Vec<Use>) {
        let Some(query) = self.queries.at(node) else {
            self.unknown.push("exists");
            return;
        };
        uses.push(Use::rows(query));
        let mut pending = vec![query];
        while let Some(at) = pending.pop() {
            let counted = self.queries.tails(at).iter().any(|tail| tail.limited);
            if let Body::Set { filters: false, branches, .. } = &self.queries.all[at].body
                && !counted
            {
                self.existing.insert(at);
                pending.extend(branches);
            }
        }
    }

    /// Adds to `uses` what `star`, a `*` that is an argument at `stand`, reads with `kind`: every column that it
    /// lists; and what is unknown, where it does not list them all.
    fn star(&mut self, stand: &Stand, star: &'t Star, kind: Kind, uses: &mut Vec<Use>) {
        let queries = self.queries;
        let Heading { known, all, .. } = queries.starred(&queries.all[stand.query].from, (0, star), self.sql);
        if all.is_err() || known.is_empty() {
            let detail = "a function reads every column of a source whose columns are unknown".to_string();
            let missed = Missed { whole: true, ..Missed::of(GapReason::UnattributedUse, detail) };
            uses.push(self.missed(kind, missed));
        }
        for column in known {
            self.valued(stand, &column.value, kind, uses);
        }
    }

    /// Adds to `uses` what `node`, a name at `stand`, or a path into the value of what it names, reads with
    /// `kind`.
    fn name(&mut self, stand: &Stand, node: &'t Expression, kind: Kind, uses: &mut Vec<Use>) {
        if let Some((source, place)) = self.sql.place(node) {
            let source = source.and_then(|source| self.sql.name(source));
            let named = self.queries.at_place(stand, source.as_ref(), place);
            return self.meant(named, &[format!("${place}")], kind, uses);
        }
        let Some(parts) = self.sql.path(node) else {
            // A path into the value of another expression, or a name that the parser made.
            let Expression::Dot(dot) = node else { return self.unknown.push("a name of the parser's own") };
            return self.read(stand, &dot.this, kind.max(Kind::Derive), uses);
        };
        self.parts(stand, &parts, kind, uses);
    }

    /// Adds to `uses` what `parts`, those of a name at `stand`, read with `kind`; nothing for the number of a
    /// sequence, unless a source has its name.
    pub fn parts(&mut self, stand: &Stand, parts: &[Name], kind: Kind, uses: &mut Vec<Use>) {
        let counted = parts.len() > 1 && self.sql.dialect.is_of_sequence(&parts[parts.len() - 1].to_string());
        if self.parameters.contains(&parts[0]) || counted && self.queries.qualified(stand, parts).is_none() {
            return;
        }
        let named = self.queries.named(stand, parts);
        self.meant(named, parts, kind, uses);
    }

    /// Adds to `uses` what `named` reads with `kind`, which a name whose parts are `parts` means.
    fn meant(&mut self, named: Named, parts: &[impl Display], kind: Kind, uses: &mut Vec<Use>) {
        let within = |path: bool| if path { kind.max(Kind::Derive) } else { kind };
        match named {
            Named::Column(seen, path) => {
                let before = uses.len();
                self.seen(&seen, within(path), uses);
                self.named.extend(uses[before..].iter().map(|used| used.read));
            }
            Named::Alias(query, column, path) => {
                self.named.insert(Used::Column(query, column));
                self.output(query, column, within(path), uses);
            }
            Named::Untold(source) => self.untold(source, parts, kind, uses),
            Named::Unresolved(detail) => {
                uses.push(self.missed(kind, Missed::of(GapReason::UnresolvedReference, detail)));
            }
            Named::Unqualified => {
                let (table, name) = (&parts[0], &parts[parts.len() - 1]);
                let refused = format!("Unknown table or alias '{table}' referenced by column '{name}'");
                self.refused.get_or_insert(refused);
            }
        }
    }

    /// Adds to `uses` what `parts`, a name of a column of the source at `source` that is not known to be one,
    /// reads with `kind`: of a function, what any of its columns is computed from; nothing where a relation
    /// leaves the columns of the source unknown, which a gap says; and what is unknown elsewhere.
    pub fn untold(&mut self, source: usize, parts: &[impl Display], kind: Kind, uses: &mut Vec<Use>) {
        let source = &self.queries.sources[source];
        match (&source.what, &source.columns.all) {
            (Origins::Query(query), _) if self.queries.gives_rows(source) => {
                let last = self.queries.all[*query].columns.known.len() - 1;
                uses.push(Use { kind, read: Used::Column(*query, last) });
            }
            (_, Err(Some(_))) => {}
            _ => {
                let detail = format!("nobody can tell whether {} is a column", parts[parts.len() - 1]);
                uses.push(self.missed(kind, Missed::of(GapReason::UnresolvedReference, detail)));
            }
        }
    }

    /// Adds to `uses` what the output column at `column` of the query at `query` reads by its value, where
    /// an expression of that query, or of one that it holds, reads it with `kind`, by its name.
    pub fn output(&mut self, query: usize, column: usize, kind: Kind, uses: &mut Vec<Use>) {
        let read = self.columns[query].get(column).into_iter().flatten();
        uses.extend(read.map(|read| Use { kind: read.kind.max(kind), read: read.read }));
    }

    /// The use with `kind` of what is unknown, as `missed` says.
    pub fn missed(&mut self, kind: Kind, missed: Missed) -> Use {
        self.gaps.push(missed);
        Use { kind, read: Used::Gap(self.gaps.len() - 1) }
    }

    /// Adds to `uses` what `seen`, a column that the sources of a query show, reads with `kind`: a column of
    /// a step or of a relation; of a key that a join merges, both sides, as [`Kind::of_sides`] says.
    pub fn seen(&mut self, seen: &Seen, kind: Kind, uses: &mut Vec<Use>) {
        let (source, column) = match seen {
            Seen::Column(source, column) => (*source, *column),
            Seen::Merged(kept, sides) => {
                let sides = sides.iter().zip(kind.of_sides(*kept));
                return sides.for_each(|(side, kind)| self.seen(side, kind, uses));
            }
            Seen::Unknown => return,
        };
        let read = match &self.queries.sources[source].what {
            Origins::Query(query) => Used::Column(*query, column),
            Origins::Relation(relation, columns) => {
                let end = End { relation: relation.clone(), column: columns[column].clone() };
                let next = self.ends.len();
                let index = *self.known.entry(end.clone()).or_insert(next);
                if index == next {
                    self.ends.push(end);
                }
                Used::End(index)
            }
        };
        uses.push(Use { kind, read });
    }

    /// The windows of the query at `stand` that `over` names, the first one first, each named by that
    /// before it.
    fn windows(&self, stand: &Stand, over: &Over) -> Vec<&'t Over> {
        let Body::Select(select) = &self.queries.all[stand.query].body else { return Vec::new() };
        let named = |over: &Over| {
            let name = self.sql.name(over.window_name.as_ref()?);
            let is = |window: &&NamedWindow| self.sql.name(&window.name) == name;
            select.windows.iter().flatten().find(is).map(|window| &window.spec)
        };
        // A window cannot name itself, but a text may say so.
        let windows = std::iter::successors(named(over), |over| named(over));
        windows.take(select.windows.as_ref().map_or(0, Vec::len)).collect()
    }

    /// The expressions of the windows that `over`, at `stand`, names: their partitions, their orders and
    /// their frames.
    pub fn window_keys(&self, stand: &Stand, over: &Over) -> Vec<&'t Expression> {
        self.windows(stand, over).into_iter().flat_map(Uses::keys_of).collect()
    }

    /// The expressions of the window `over`: its partition, its order and its frame.
    pub fn keys_of<'e>(over: &'e Over) -> Vec<&'e Expression> {
        let bound = |bound: &'e WindowFrameBound| match bound {
            WindowFrameBound::Preceding(count)
            | WindowFrameBound::Following(count)
            | WindowFrameBound::Value(count) => Some(&**count),
            _ => None,
        };
        let bounds = over.frame.iter().flat_map(|frame| std::iter::once(&frame.start).chain(&frame.end));
        let ordered = over.order_by.iter().map(|key| &key.this);
        over.partition_by.iter().chain(ordered).chain(bounds.filter_map(bound)).collect()
    }

    /// Whether `over`, at `stand`, or a window that it names, orders its rows by a key that tells them
    /// apart: one that names a column outside the queries that it holds.
    pub fn orders(&self, stand: &Stand, over: &Over) -> bool {
        let named = self.windows(stand, over);
        let mut keys = std::iter::once(over).chain(named).flat_map(|over| &over.order_by);
        keys.any(|key| !self.queries.names_in(&key.this, self.sql).is_empty())
    }
}

impl Missed {
    /// What is unknown of each column that it reaches, for `reason`, as `detail` says.
    pub fn of(reason: GapReason, detail: String) -> Missed {
        Missed { reason, relation: None, detail, whole: false }
    }

    /// What is unknown where a `*` leaves the columns of a query so, by `relation` if it is one.
    pub fn starred(relation: Option<String>) -> Missed {
        let missed = Missed::of(GapReason::Wildcard, "the columns of a * are unknown".to_string());
        Missed { relation, whole: true, ..missed }
    }

    /// The gap that says so of `column`, an output column that reaches it, if any.
    pub fn gap(&self, column: Option<&Name>) -> Gap {
        let column = column.filter(|_| !self.whole).cloned();
        Gap { relation: self.relation.clone(), ..Gap::of(self.reason, column, self.detail.as_str()) }
    }
}

/// Whether the columns of the function `name` are all computed from its arguments: one of a schema is the
/// user's own, whatever its last part.
pub fn followed(name: &str) -> bool {
    FOLLOWED.contains(&&*name.trim().to_lowercase())
}
