// SPDX-License-Identifier: EUPL-1.2
//! The ways through what queries read, from an output column of the outermost one down to the columns
//! of relations: which of them it reaches, with which kind, and by which steps.

use std::collections::{HashMap, HashSet};

use crate::answer::{ClauseAt, ClauseReads, Hop, Kind, Paths, Use, Used, Uses};
use crate::engine::scoped::ClauseUse;

/// The number of ways past which the paths of an edge are not listed.
const LISTED: usize = 1000;

/// The ways through what the queries of a tree read, `uses`; with, where paths are asked for, the step
/// that each query is, by its index among the steps of the write, none for a query that is no step.
pub struct Ways<'u, 'q, 't> {
    pub uses: &'u Uses<'q, 't>,
    pub steps: Option<&'u [Option<usize>]>,
}

/// What an output column reaches: each with the kinds of the ways to it.
pub type Reached = HashMap<Used, HashSet<Kind>>;

/// Where a way stands in a query: at one of its columns, or, without one, at its rows; and whether only
/// what gives that column its value is read there, its rows being read by another way.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Standing {
    query: usize,
    column: Option<usize>,
    valued: bool,
}

impl Ways<'_, '_, '_> {
    /// All that `uses` reach, through columns and rows of queries, these among them; with the kinds of
    /// the ways to each, the last in the order of the kinds along each way. Where they are `valued`, no way
    /// goes through rows.
    pub fn reached(&self, uses: &[Use], valued: bool) -> Reached {
        let (mut pending, mut reached) = (uses.to_vec(), Reached::new());
        while let Some(Use { kind, read }) = pending.pop() {
            if !reached.entry(read).or_default().insert(kind) {
                continue;
            }
            let after = |next: &Use| Use { kind: kind.max(next.kind), read: next.read };
            match read {
                Used::Column(query, column) => {
                    pending.extend(self.uses.columns[query].get(column).into_iter().flatten().map(after));
                }
                Used::Rows(query) if !valued => {
                    pending.extend(self.uses.rows[query].iter().flat_map(|deciding| &deciding.uses).map(after));
                }
                Used::Rows(_) | Used::End(_) | Used::Gap(_) => {}
            }
        }
        reached
    }

    /// The clauses that decide the rows of the queries of `read`, what the output columns reach, by their
    /// index among those of the write, as `clause` gives it, if it does, each with the ends that it reads: those
    /// of a query that it holds are read by the clauses of this query, which stand in it. None where nobody asks
    /// for paths.
    pub fn clauses(&self, read: &HashSet<Used>, clause: &dyn Fn(&ClauseUse) -> Option<usize>) -> Vec<ClauseReads> {
        let rows = |used: &Used| if let Used::Rows(query) = used { Some(*query) } else { None };
        let queries = read.iter().filter(|_| self.steps.is_some()).filter_map(rows);
        let held = queries.flat_map(|query| (0..self.uses.rows[query].len()).map(move |at| [query, at]));
        held.filter_map(|at| self.clause(at, clause)).collect()
    }

    /// The clause at `at`, by the index of its query and by its own there, as [`Ways::clauses`] gives it; none
    /// for what decides rows and stands in no clause.
    pub fn clause(&self, at: [usize; 2], clause: &dyn Fn(&ClauseUse) -> Option<usize>) -> Option<ClauseReads> {
        let deciding = &self.uses.rows[at[0]][at[1]];
        let (path, head) = deciding.clause.as_ref()?;
        let held = ClauseUse { path: path.clone(), at: None, expression: head };
        let clause = clause(&held).map(ClauseAt::Placed);
        let clause = clause.unwrap_or_else(|| ClauseAt::Unplaced(at, held.keyword().to_string()));
        let ends = self.reached(&deciding.uses, true).into_keys().filter_map(|read| match read {
            Used::End(end) => Some(self.uses.ends[end].clone()),
            _ => None,
        });
        Some(ClauseReads { clause, reads: ends.collect(), edges: Vec::new() })
    }

    /// The paths by which the output column at `column` of the outermost query reaches each end, by its
    /// index; none for one that it reaches by too many ways.
    pub fn paths(&self, column: usize) -> HashMap<usize, Paths> {
        let Some(steps) = self.steps else { return HashMap::new() };
        let start = Standing { query: 0, column: Some(column), valued: false };
        let mut counted = HashMap::new();
        self.count(start, &mut counted);
        let paths = counted[&start].iter().map(|(end, count)| {
            let listed = (*count <= LISTED).then(|| {
                let mut paths = Vec::new();
                self.list(start, *end, steps, &counted, &mut Vec::new(), &mut paths);
                // A way that crosses no step has no path; and two ways may differ outside the steps alone.
                let mut once = HashSet::new();
                paths.retain(|path| !path.is_empty() && once.insert(path.clone()));
                paths
            });
            (*end, listed)
        });
        paths.collect()
    }

    /// Records in `counted` how many ways there are from `standing` to each end, and from each place that
    /// these ways go through. A way that comes back to a place that it left, through a CTE that reads
    /// itself, is not followed again.
    fn count(&self, standing: Standing, counted: &mut HashMap<Standing, HashMap<usize, usize>>) {
        if counted.contains_key(&standing) {
            return;
        }
        // Nothing yet, for a way that comes back here.
        counted.insert(standing, HashMap::new());
        let mut ends: HashMap<usize, usize> = HashMap::new();
        for (_, next) in self.next(standing) {
            match next {
                Ok(end) => *ends.entry(end).or_default() += 1,
                Err(next) => {
                    self.count(next, counted);
                    counted[&next].iter().for_each(|(end, count)| {
                        let ways = ends.entry(*end).or_default();
                        *ways = ways.saturating_add(*count);
                    });
                }
            }
        }
        counted.insert(standing, ends);
    }

    /// Adds to `paths` the path of each way from `standing` to `end`, `after` the places of the way to
    /// `standing`, each with the kind of what it reads next; `counted` says from which places a way leads
    /// there.
    fn list(
        &self,
        standing: Standing,
        end: usize,
        steps: &[Option<usize>],
        counted: &HashMap<Standing, HashMap<usize, usize>>,
        after: &mut Vec<(Standing, Kind)>,
        paths: &mut Vec<Vec<Hop>>,
    ) {
        for (kind, next) in self.next(standing) {
            after.push((standing, kind));
            match next {
                Ok(found) if found == end => paths.push(self.path(after, steps)),
                Err(next) if counted[&next].contains_key(&end) && !after.iter().any(|(left, _)| *left == next) => {
                    self.list(next, end, steps, counted, after, paths);
                }
                _ => {}
            }
            after.pop();
        }
    }

    /// The path of a way that goes through the places `after`, each with the kind of what it reads next: a
    /// hop for each that is in a step, the last first, with the kinds of those after it that are in none.
    pub fn path(&self, after: &[(Standing, Kind)], steps: &[Option<usize>]) -> Vec<Hop> {
        let mut path: Vec<Hop> = Vec::new();
        for (left, kind) in after {
            if let Some(step) = steps[left.query] {
                let column = left.column.and_then(|column| self.uses.named(left.query, column));
                path.push(Hop { step, column, kind: *kind });
            } else if let Some(hop) = path.last_mut() {
                hop.kind = hop.kind.max(*kind);
            }
        }
        path.reverse();
        path
    }

    /// Where the ways from `standing` go next, each once, with the kind of what is read: an end, by its
    /// index, or another place. The rows of a source go with the column that is read of it, where one
    /// is: a clause reads the values alone of the columns of the sources.
    fn next(&self, standing: Standing) -> Vec<(Kind, Result<usize, Standing>)> {
        let mut found = Vec::new();
        let valued = standing.column.and_then(|column| self.uses.columns[standing.query].get(column));
        let valued = valued.map_or(&[][..], Vec::as_slice);
        self.go(valued, standing.valued, valued, &mut found);
        if !standing.valued {
            let deciding = &self.uses.rows[standing.query];
            deciding
                .iter()
                .filter(|deciding| deciding.clause.is_some())
                .for_each(|deciding| self.go(&deciding.uses, true, &deciding.uses, &mut found));
            deciding
                .iter()
                .filter(|deciding| deciding.clause.is_none())
                .for_each(|deciding| self.go(&deciding.uses, true, valued, &mut found));
        }
        let mut once = HashSet::new();
        found.retain(|next| once.insert(*next));
        found
    }

    /// Adds to `found` where `uses` go, but for the rows of a query of which `beside`, read with them,
    /// read a column; to their values alone where they are `valued`, unless they read the rows too.
    fn go(&self, uses: &[Use], valued: bool, beside: &[Use], found: &mut Vec<(Kind, Result<usize, Standing>)>) {
        let read = |query| beside.iter().any(|other| other.read.step() == Some(query));
        for used in uses {
            let next = match used.read {
                Used::End(end) => Ok(end),
                Used::Rows(query) if !read(query) => Err(Standing { query, column: None, valued: false }),
                Used::Column(query, column) => {
                    let valued = valued && !uses.contains(&Use::rows(query));
                    Err(Standing { query, column: Some(column), valued })
                }
                Used::Rows(_) | Used::Gap(_) => continue,
            };
            found.push((used.kind, next));
        }
    }
}
