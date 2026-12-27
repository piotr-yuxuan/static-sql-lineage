// SPDX-License-Identifier: EUPL-1.2
//! The columns that a write cannot lose, those that its text names or takes by their places, whether an edge comes
//! from them or not.

use std::collections::{HashMap, HashSet};

use polyglot_sql::expressions::{Expression, Star};

use crate::answer::{Kind, Use, Used, Uses};
use crate::engine::query::{Body, Seen, Stand, Value};
use crate::engine::workaround;
use crate::shared::end::End;

impl<'t> Uses<'_, 't> {
    /// Reads, for what they name alone, the names in the query at `at` from which no edge comes: the keys of an
    /// order after which every row is kept; those that [`Uses::keys_apart`] gives; and the columns that a `*`
    /// leaves out, renames or replaces. What is unknown of these, or refused, is not told.
    pub fn read_edgeless(&mut self, at: usize) {
        let (gaps, unknown, refused) = (self.gaps.len(), self.unknown.len(), self.refused.clone());
        let (stand, mut uses) = (self.stand(at), self.ordering(at, Kind::Rows));
        self.keys_apart(at).into_iter().for_each(|key| self.read(&stand, key, Kind::Rows, &mut uses));
        self.stars(at).into_iter().for_each(|star| self.read_star_changes(&stand, star));
        self.gaps.truncate(gaps);
        self.unknown.truncate(unknown);
        self.refused = refused;
    }

    /// The keys of the windows that the query at `at` defines, whether something reads them or not, and those of its
    /// `DISTRIBUTE BY`; or, of a pivot, the names of its `GROUP BY`.
    pub fn keys_apart(&self, at: usize) -> Vec<&'t Expression> {
        let query = &self.queries.all[at];
        match (&query.body, query.node) {
            (Body::Select(select), _) => {
                let windows = select.windows.iter().flatten().flat_map(|window| Uses::keys_of(&window.spec));
                windows.chain(select.distribute_by.iter().flat_map(|spread| &spread.expressions)).collect()
            }
            (_, Expression::Pivot(pivot)) => {
                pivot.group.iter().flat_map(|group| self.queries.names_in(group, self.sql)).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Each `*` in the select list of the query at `at`, outside the queries that it holds.
    pub fn stars(&self, at: usize) -> Vec<&'t Star> {
        let Body::Select(select) = &self.queries.all[at].body else { return Vec::new() };
        let held = select.expressions.iter().flat_map(|item| self.queries.outside(item, |_| false));
        held.filter_map(|node| if let Expression::Star(star) = node { Some(star) } else { None }).collect()
    }

    /// Reads, for what they name alone, the columns that `star`, in the select list at `stand`, leaves out,
    /// renames or replaces.
    pub fn read_star_changes(&mut self, stand: &Stand, star: &'t Star) {
        let from = star.table.iter().flat_map(|table| workaround::qualified(table, self.sql)).collect::<Vec<_>>();
        let renamed = star.rename.iter().flatten().map(|(name, _)| name);
        let others = renamed.chain(star.replace.iter().flatten().map(|item| &item.alias));
        for name in star.except.iter().flatten().chain(others) {
            let named = workaround::qualified(name, self.sql);
            let parts = if named.len() == 1 { [&from[..], &named].concat() } else { named };
            self.parts(stand, &parts, Kind::Rows, &mut Vec::new());
        }
    }

    /// What gives its value to `read` through `*` and set operations alone, itself where several things do, `met`
    /// being what is found so far.
    pub fn origin(&self, read: Used, met: &mut HashMap<Used, Used>) -> Used {
        if let Some(origin) = met.get(&read) {
            return *origin;
        }
        met.insert(read, read);
        let origins = self.passed(read).iter().map(|used| self.origin(used.read, met)).collect::<Vec<_>>();
        let alone = origins.first().filter(|first| origins.iter().all(|origin| origin == *first));
        let origin = *alone.unwrap_or(&read);
        met.insert(read, origin);
        origin
    }

    /// What `read` hands on without a name of its own: what the column of a query that a `*` or a set operation
    /// gives reads; nothing for any other.
    fn passed(&self, read: Used) -> &[Use] {
        let Used::Column(query, column) = read else { return &[] };
        match self.queries.all[query].columns.known.get(column).map(|output| &output.value) {
            Some(Value::Listed(..) | Value::Branches(_)) => &self.columns[query][column],
            _ => &[],
        }
    }

    /// Keeps, among what the text names, each column that a list of names takes by its place, or, for the first query,
    /// the statement, where it takes them `by_place`: without it, those after it would move.
    pub fn listed_by_place(&mut self, by_place: bool) {
        let queries = self.queries;
        for (at, query) in queries.all.iter().enumerate() {
            let taken = if by_place && at == 0 { usize::MAX } else { query.taken };
            self.mentioned.extend(self.every(at).take(taken));
        }
        for (at, source) in queries.sources.iter().enumerate() {
            let (taken, mut uses) = (source.taken.min(source.columns.known.len()), Vec::new());
            (0..taken).for_each(|column| self.seen(&Seen::Column(at, column), Kind::Rows, &mut uses));
            self.mentioned.extend(uses.into_iter().map(|used| used.read));
        }
    }

    /// Keeps, among what the text names, each column of the branches of a set operation that pairs them by their
    /// places, unless both give the same columns of the same relations, and so lose them together.
    pub fn paired_by_place(&mut self) {
        let mut met = HashMap::new();
        for query in self.queries.all.iter().rev() {
            let Body::Set { by_name: false, branches, .. } = query.body else { continue };
            let origins = branches.map(|branch| Vec::from_iter(self.every(branch).map(|at| self.origin(at, &mut met))));
            if origins[0] != origins[1] {
                self.mentioned.extend(branches.map(|branch| self.every(branch)).into_iter().flatten());
            }
        }
    }

    /// The columns of relations that the text names, each once: those that a name means, or that are taken by their
    /// places, and those that a `*` of a step takes, where such a column is the one that it gives.
    pub fn mentions(&self) -> Vec<End> {
        let (mut pending, mut met) = (Vec::from_iter(self.mentioned.iter().copied()), HashSet::new());
        while let Some(read) = pending.pop() {
            if met.insert(read) {
                pending.extend(self.passed(read).iter().map(|used| used.read));
            }
        }
        let ends = met.into_iter().filter_map(|read| if let Used::End(end) = read { Some(end) } else { None });
        ends.map(|end| self.ends[end].clone()).collect()
    }
}
