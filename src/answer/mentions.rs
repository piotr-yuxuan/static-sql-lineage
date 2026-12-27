// SPDX-License-Identifier: EUPL-1.2
//! The columns that the text of a write names, whether an edge comes from them or not.

use std::collections::HashSet;

use polyglot_sql::expressions::{Expression, Over, Star};

use crate::answer::{Kind, Used, Uses};
use crate::engine::query::{Body, Stand, Value};
use crate::engine::workaround;
use crate::shared::end::End;

impl<'t> Uses<'_, 't> {
    /// Reads, for what they name alone, the names in the query at `at` from which no edge comes: the keys of an
    /// order after which every row is kept; those that [`Uses::keys_apart`] gives; and the columns that a `*`
    /// leaves out, renames or replaces. What is unknown of these, or refused, is not told.
    pub fn unread(&mut self, at: usize) {
        let (gaps, unknown, refused) = (self.gaps.len(), self.unknown.len(), self.refused.clone());
        let (stand, mut uses) = (self.stand(at, self.sql.dialect.reads_aliases()), Vec::new());
        let ordered = self.queries.tails(at).into_iter().flat_map(|tail| tail.keys);
        ordered.for_each(|key| self.key(&stand, key, true, Kind::Rows, &mut uses));
        self.keys_apart(at).into_iter().for_each(|key| self.read(&stand, key, Kind::Rows, &mut uses));
        self.stars(at).into_iter().for_each(|star| self.but(&stand, star));
        self.gaps.truncate(gaps);
        self.unknown.truncate(unknown);
        self.refused = refused;
    }

    /// The keys of the windows that the query at `at` defines, whether something reads them or not; or, of a
    /// pivot, the names of its `GROUP BY`.
    pub fn keys_apart(&self, at: usize) -> Vec<&'t Expression> {
        let query = &self.queries.all[at];
        match (&query.body, query.node) {
            (Body::Select(select), _) => {
                let windows = select.windows.iter().flatten().map(|window| &window.spec);
                let keys =
                    |window: &'t Over| window.partition_by.iter().chain(window.order_by.iter().map(|key| &key.this));
                windows.flat_map(keys).collect()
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
    pub fn but(&mut self, stand: &Stand, star: &'t Star) {
        let from = star.table.iter().flat_map(|table| workaround::qualified(table, self.sql)).collect::<Vec<_>>();
        let renamed = star.rename.iter().flatten().map(|(name, _)| name);
        let others = renamed.chain(star.replace.iter().flatten().map(|item| &item.alias));
        for name in star.except.iter().flatten().chain(others) {
            let named = workaround::qualified(name, self.sql);
            let parts = if named.len() == 1 { [&from[..], &named].concat() } else { named };
            self.parts(stand, &parts, Kind::Rows, &mut Vec::new());
        }
    }

    /// The columns of relations that the text names, each once: those that a name means, and those that a `*`
    /// of a step takes, where a name means the column that it gives.
    pub fn mentions(&self) -> Vec<End> {
        let (mut pending, mut met) = (Vec::from_iter(self.named.iter().copied()), HashSet::new());
        while let Some(read) = pending.pop() {
            if met.insert(read)
                && let Used::Column(query, column) = read
                && let Some(output) = self.queries.all[query].columns.known.get(column)
                && let Value::Listed(..) | Value::Branches(_) = output.value
            {
                pending.extend(self.columns[query][column].iter().map(|used| used.read));
            }
        }
        let ends = met.into_iter().filter_map(|read| if let Used::End(end) = read { Some(end) } else { None });
        ends.map(|end| self.ends[end].clone()).collect()
    }
}
