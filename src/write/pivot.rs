// SPDX-License-Identifier: EUPL-1.2
//! Pivots and unpivots, each read as a query over what it reads, whatever its form.

use polyglot_sql::expressions::{Expression, Identifier, Pivot};

use crate::engine::query::{Body, Heading, Origins, Output, Shown, Source, Value};
use crate::engine::workaround;
use crate::shared::name::Name;
use crate::write::queries::{Joining, Nesting};

/// What an unpivot says: the columns that it lists, together where several give the values of one row; the
/// name of its column of names, and those of its columns of values; and whether it keeps a row whose
/// values are null.
pub struct Unpivoted<'t> {
    cells: Vec<Vec<&'t Expression>>,
    named: Option<Name>,
    values: Vec<Option<Name>>,
    nulls: bool,
}

impl<'t> Nesting<'_, 't> {
    /// The source that `node`, a pivot or an unpivot that the query at `step` is, is by its alias.
    pub fn pivot_source(&self, step: usize, node: &Expression) -> Source {
        let alias = match node {
            Expression::Pivot(pivot) => pivot.alias.as_ref(),
            Expression::Unpivot(unpivot) => unpivot.alias.as_ref(),
            _ => None,
        };
        let parts = alias.and_then(|alias| self.sql.name(alias)).into_iter().collect();
        Source { parts, what: Origins::Query(step), columns: self.found.all[step].names(), taken: 0, hidden: false }
    }

    /// Reads the query at `index`, which `node`, a pivot or an unpivot, is, over the `FROM` that `joining`
    /// gives or, where it gives none, over the source that it names, and whose first columns `list` names:
    /// the columns of what it reads that it keeps, then its own. Where the dialect does not say in which order
    /// they come, or how one is named, they are not all known.
    pub fn pivoted(&mut self, index: usize, node: &'t Expression, mut joining: Joining<'t>, list: &'t [Identifier]) {
        let (input, own, with) = match node {
            Expression::Pivot(pivot) => (&pivot.this, &pivot.alias_columns[..], pivot.with.as_ref()),
            Expression::Unpivot(unpivot) => (&unpivot.this, &unpivot.alias_columns[..], None),
            _ => return self.unread(index, node),
        };
        self.with(index, with);
        if joining.from.sources.is_empty() {
            self.pivoting(index, input, &mut joining);
        }
        let all = joining.from.starred(&self.found).all;
        self.found.all[index].from = joining.from;
        // Its subqueries are read first, so that no name in one is taken for a column that it names.
        self.inner(index, vec![node]);
        let mut known = match node {
            Expression::Pivot(pivot) if !pivot.unpivot => self.spread(index, pivot),
            _ => self.gathered(index, node),
        };
        let named = known.iter().all(|column| column.name.is_some());
        self.found.all[index].unsaid.all = named.then_some(()).ok_or(None);
        self.apart(&mut known);
        let count = known.len();
        let columns = self.relisted(Heading::of(known, all), own, Output::renamed);
        let columns = columns.named(self.sql.dialect.pivots() || own.len() >= count);
        self.found.all[index].columns = self.relisted(columns, list, Output::renamed);
    }

    /// Takes its name from each of `columns`, those of a pivot or an unpivot, that is one of those before it, where the
    /// dialect tells them apart by a number: it does so before a list names some of them, and nobody can tell it here.
    pub fn apart(&self, columns: &mut [Output<'t>]) {
        let mut names = Heading::of(columns.iter().map(|column| column.name.clone()).collect(), Err(None));
        self.numbered(&mut names);
        columns.iter_mut().zip(names.known).for_each(|(column, name)| column.renamed(name));
    }

    /// Keeps `body` as that of the query at `index`, a pivot or an unpivot, by the clause that it stands in or,
    /// for DuckDB's statement, which stands in none, by its own word, `word`.
    pub fn decided(&mut self, index: usize, word: &'static str, body: Body<'t>) {
        let query = &mut self.found.all[index];
        query.body = body;
        if query.clause.words.is_empty() {
            query.clause.words = word;
        }
    }

    /// Reads `input`, what a pivot, the query at `index`, reads, into `joining`.
    pub fn pivoting(&mut self, index: usize, input: &'t Expression, joining: &mut Joining<'t>) {
        let Some(table) = workaround::pivoted(input) else {
            return self.source(index, input, "FROM".into(), joining);
        };
        if let Some(source) = self.relation(&table) {
            self.add(source, joining);
        }
    }

    /// The columns of `pivot`, the query at `index`: those by which it groups; then one for each of its
    /// values, or for each of these with one of each other list, and for each aggregate, computed from what
    /// the aggregate reads and from what the values are of. Without a list, the values come from the data, and
    /// nobody can name their columns: one stands for them all, without a name.
    pub fn spread(&mut self, index: usize, pivot: &'t Pivot) -> Vec<Output<'t>> {
        let (aggregates, fields) = match pivot.fields.is_empty() {
            true => (&pivot.using, &pivot.expressions),
            false => (&pivot.expressions, &pivot.fields),
        };
        let (of, values): (Vec<_>, Vec<_>) = fields.iter().map(Self::listed_values).unzip();
        let read: Vec<&Expression> = aggregates.iter().chain(of.iter().copied()).collect();
        let grouping = self.grouping(index, pivot.group.as_deref(), &read);
        let (sql, alone) = (self.sql, aggregates.len() < 2);
        let mut given: Vec<Option<&Expression>> = aggregates.iter().map(Some).collect();
        given.resize(given.len().max(1), None);
        let mut columns: Vec<Output> = grouping.iter().map(Shown::listed).collect();
        // None stands for the values that the data gives.
        let combined = Self::combined(values).map_or(vec![None], |all| all.into_iter().map(Some).collect());
        for (values, aggregate) in combined.iter().flat_map(|values| given.iter().map(move |given| (values, *given))) {
            let name = |values: &Vec<_>| sql.dialect.name_of_pivoted(values, aggregate, alone, &sql.chars);
            let read = aggregate.into_iter().chain(of.iter().copied()).collect();
            columns.push(Output::of(values.as_ref().and_then(name), Value::Computed(read)));
        }
        self.decided(index, "PIVOT", Body::Pivot(grouping.into_iter().map(|shown| shown.seen).collect(), Vec::new()));
        columns
    }

    /// The columns that the pivot at `index` groups by, among those of what it reads: those that its
    /// `GROUP BY`, `group`, names or, without one, those that `read`, its aggregates and what its values are
    /// of, do not.
    pub fn grouping(&self, index: usize, group: Option<&'t Expression>, read: &[&'t Expression]) -> Vec<Shown> {
        let named = self.found.columns_named(index, group.as_ref().map_or(read, std::slice::from_ref), self.sql);
        let shown = self.found.all[index].from.shown.iter().filter(|shown| !self.found.hides(&shown.seen));
        shown.filter(|shown| named.iter().any(|seen| seen.meets(&shown.seen)) == group.is_some()).cloned().collect()
    }

    /// What `node`, an unpivot of either form, says. DuckDB names its columns `name` and `value` without an
    /// `INTO`.
    pub fn unpivoted(&self, node: &'t Expression) -> Option<Unpivoted<'t>> {
        let (listed, nulls, name, values) = match node {
            Expression::Unpivot(unpivot) => {
                let values = std::iter::once(&unpivot.value_column).chain(&unpivot.extra_value_columns);
                let values = values.map(|name| self.sql.name(name)).collect();
                (&unpivot.columns, unpivot.include_nulls, self.sql.name(&unpivot.name_column), values)
            }
            Expression::Pivot(pivot) => {
                let (name, values) = match pivot.into.as_deref() {
                    Some(Expression::UnpivotColumns(into)) => {
                        (self.worded(&into.this), into.expressions.iter().map(|value| self.worded(value)).collect())
                    }
                    _ => (self.sql.dialect.name_kept("name", false), vec![self.sql.dialect.name_kept("value", false)]),
                };
                (&pivot.expressions, pivot.include_nulls, name, values)
            }
            _ => return None,
        };
        Some(Unpivoted {
            cells: listed.iter().map(Unpivoted::cell).collect(),
            named: name,
            values,
            nulls: nulls == Some(true),
        })
    }

    /// The name that `node`, one that DuckDB's `INTO` gives, is.
    fn worded(&self, node: &Expression) -> Option<Name> {
        match node {
            Expression::Var(word) => self.sql.dialect.name_kept(&word.this, false),
            _ => self.sql.path(node)?.pop(),
        }
    }

    /// The columns of the unpivot `node`, the query at `index`: those that it does not list; that of names,
    /// which holds no value; and those of values, which hold in turn what each listed column does. The listed
    /// ones decide its rows, unless it keeps those whose values are null.
    pub fn gathered(&mut self, index: usize, node: &'t Expression) -> Vec<Output<'t>> {
        let Some(Unpivoted { cells, named, values, nulls }) = self.unpivoted(node) else { return Vec::new() };
        let listed: Vec<&Expression> = cells.iter().flatten().copied().collect();
        let mut columns: Vec<Output> = self.grouping(index, None, &listed).iter().map(Shown::listed).collect();
        columns.push(Output::of(named, Value::Each(Vec::new())));
        let given = |at: usize| Value::Each(cells.iter().filter_map(|cell| cell.get(at).copied()).collect());
        columns.extend(values.into_iter().enumerate().map(|(at, name)| Output::of(name, given(at))));
        self.decided(index, "UNPIVOT", Body::Pivot(Vec::new(), if nulls { Vec::new() } else { listed }));
        columns
    }

    /// What the values of `field`, one of a pivot's, are of; and these values, none where they come from the data.
    pub fn listed_values(field: &'t Expression) -> (&'t Expression, Option<Vec<&'t Expression>>) {
        let Expression::In(field) = field else { return (field, None) };
        let asked = |value: &Expression| {
            use Expression as Is;
            matches!(value, Is::PivotAny(_) | Is::Subquery(_) | Is::Select(_) | Is::Star(_))
        };
        let known = field.query.is_none() && field.unnest.is_none() && !field.expressions.iter().any(asked);
        (&field.this, known.then(|| field.expressions.iter().collect()))
    }

    /// One of each of `lists`, in each way, the first list varying the least; none where one is not known.
    pub fn combined(lists: Vec<Option<Vec<&'t Expression>>>) -> Option<Vec<Vec<&'t Expression>>> {
        lists.into_iter().try_fold(vec![Vec::new()], |before, values| {
            let values = values?;
            let with = |before: &Vec<&'t Expression>| {
                let before = before.clone();
                values.iter().map(move |value| before.iter().copied().chain([*value]).collect())
            };
            Some(before.iter().flat_map(with).collect())
        })
    }
}

impl<'t> Unpivoted<'t> {
    /// The columns that `listed`, an item of the list of an unpivot, holds, without the alias of its name.
    pub fn cell(listed: &'t Expression) -> Vec<&'t Expression> {
        match listed {
            Expression::PivotAlias(alias) => Unpivoted::cell(&alias.this),
            Expression::Alias(alias) => Unpivoted::cell(&alias.this),
            Expression::Paren(paren) => Unpivoted::cell(&paren.this),
            Expression::Tuple(tuple) => tuple.expressions.iter().collect(),
            _ => vec![listed],
        }
    }
}
