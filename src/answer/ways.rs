// SPDX-License-Identifier: EUPL-1.2
//! The ways through what queries read, from an output column of the outermost one down to the columns
//! of relations: which of them it reaches, with which kind, and by which steps.

use std::collections::{HashMap, HashSet};

use crate::answer::{ClauseAt, ClauseReads, Deciding, Hop, Kind, Paths, Use, Used, Uses};
use crate::engine::steps::QueryClause;
use crate::shared::search::Search;
use crate::shared::text::unrepeated;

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

/// Where a way stands in a query: at one of its columns, or, without one, at its rows, or at the order in which
/// they come, with the kind with which it is read; and whether only what gives that column its value is read
/// there, its rows being read by another way.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Standing {
    query: usize,
    column: Option<usize>,
    ordered: Option<Kind>,
    valued: bool,
}

/// What a way comes to once, as [`Standings::stop`] gives it.
pub type Stop = (usize, Option<usize>, bool);

/// The standings that the ways from the first of them go through; where they go next from each, with the kind of what
/// is read: an end, by its index, or another standing, by its own; the standings from which they go to each, with where
/// it stands among what is next there; and those to which one may come back, through a CTE that reads itself. A way
/// is the standings that it goes through, by their indices, each with the kind of what it reads next.
pub struct Standings {
    all: Vec<Standing>,
    next: Vec<Vec<(Kind, Result<usize, usize>)>>,
    before: HashMap<Result<usize, usize>, Vec<(usize, usize)>>,
    looped: HashSet<usize>,
}

/// The standings from which a way leads to an end, each with where what leads there stands among what is next, in
/// order.
pub type Leading = HashMap<usize, Vec<usize>>;

impl Standings {
    /// The query of the standing at `at`, its column, none for its rows, and whether it is their order: a way comes to
    /// each once.
    pub fn stop(&self, at: usize) -> Stop {
        let Standing { query, column, ordered, .. } = self.all[at];
        (query, column, ordered.is_some())
    }

    /// The standings from which a way leads to `end` through none of the stops of `left`.
    pub fn leading(&self, end: usize, left: &HashSet<Stop>) -> Leading {
        let (mut pending, mut leading) = (vec![Ok(end)], Leading::new());
        while let Some(read) = pending.pop() {
            let before = self.before.get(&read).into_iter().flatten();
            for (standing, at) in before.filter(|(standing, _)| !left.contains(&self.stop(*standing))) {
                let next = leading.entry(*standing).or_default();
                if next.is_empty() {
                    pending.push(Err(*standing));
                }
                next.push(*at);
            }
        }
        leading
    }

    /// The standings from which a way leads to `end` through neither `standing` nor those that `way` left, where
    /// `standing` is in a loop and several ways go on from it, so that none is followed in vain; none elsewhere.
    pub fn ahead(&self, standing: usize, end: usize, way: &[(usize, Kind)]) -> Option<Leading> {
        let after = self.next[standing].iter().filter(|(_, next)| next.is_err()).count();
        (after > 1 && self.looped.contains(&standing)).then(|| {
            let left = way.iter().map(|(left, _)| *left).chain([standing]).map(|left| self.stop(left)).collect();
            self.leading(end, &left)
        })
    }

    /// Adds to `ways` the ways to `end` from `standing`, `way` before it, until there are more than are listed;
    /// `leading` says from which standings one leads there. None comes back to a stop that it left.
    pub fn list(
        &self,
        standing: usize,
        end: usize,
        leading: &Leading,
        way: &mut Vec<(usize, Kind)>,
        ways: &mut Vec<Vec<(usize, Kind)>>,
    ) {
        let again = self.ahead(standing, end, way);
        let after = again.as_ref().unwrap_or(leading);
        for at in leading.get(&standing).into_iter().flatten() {
            if ways.len() > LISTED {
                return;
            }
            let (kind, next) = self.next[standing][*at];
            way.push((standing, kind));
            match next {
                Ok(_) => ways.push(way.clone()),
                Err(next)
                    if after.contains_key(&next) && way.iter().all(|(left, _)| self.stop(*left) != self.stop(next)) =>
                {
                    self.list(next, end, after, way, ways);
                }
                Err(_) => {}
            }
            way.pop();
        }
    }
}

impl Ways<'_, '_, '_> {
    /// What of `reached` some way comes to as what decides rows.
    pub fn by_rows(reached: &Reached) -> impl Iterator<Item = Used> {
        reached.iter().filter(|(_, kinds)| kinds.contains(&Kind::Rows)).map(|(read, _)| *read)
    }

    /// All that `uses` reach, through columns and rows of queries, these among them; with the kinds of
    /// the ways to each, the last in the order of the kinds along each way. Where they are `valued`, no way
    /// goes through rows.
    pub fn reached(&self, uses: &[Use], valued: bool) -> Reached {
        let (mut pending, mut reached) = (uses.to_vec(), Reached::new());
        while let Some(Use { kind, read }) = pending.pop() {
            if !reached.entry(read).or_default().insert(kind) {
                continue;
            }
            let after = |next: &Use| next.after(kind);
            if let Used::Column(query, column) = read {
                pending.extend(self.uses.columns[query].get(column).into_iter().flatten().map(after));
            } else if !valued || matches!(read, Used::Order(_)) {
                pending.extend(self.uses.decided(read).iter().flat_map(|deciding| &deciding.uses).map(after));
            }
        }
        reached
    }

    /// The clauses that decide the rows of the queries of `read`, what the output columns reach, or their order, by
    /// their index among those of the write, as `clause` gives it, if it does, each with the ends that it reads:
    /// those of a query that it holds are read by the clauses of this query, which stand in it. None where nobody
    /// asks for paths.
    pub fn clauses(&self, read: &HashSet<Used>, clause: &dyn Fn(&QueryClause) -> Option<usize>) -> Vec<ClauseReads> {
        let read = read.iter().filter(|_| self.steps.is_some());
        let deciding = read.flat_map(|read| self.uses.decided(*read));
        deciding.filter_map(|deciding| self.clause(deciding, clause)).collect()
    }

    /// The clause that `deciding` is, as [`Ways::clauses`] gives it; none for what decides rows and stands in no
    /// clause.
    pub fn clause(&self, deciding: &Deciding, clause: &dyn Fn(&QueryClause) -> Option<usize>) -> Option<ClauseReads> {
        let held = deciding.clause.as_ref()?;
        let clause = clause(held).map_or_else(|| ClauseAt::Unplaced(held.clone()), ClauseAt::Placed);
        let ends = self.reached(&deciding.uses, true).into_keys().filter_map(|read| match read {
            Used::End(end) => Some(self.uses.ends[end].clone()),
            _ => None,
        });
        Some(ClauseReads { clause, reads: ends.collect() })
    }

    /// The paths by which the output column at `column` of the outermost query reaches each end, by its
    /// index, the same one for each way that differs outside the steps alone; none for one that it reaches by
    /// too many ways.
    pub fn paths(&self, column: usize) -> HashMap<usize, Paths> {
        let Some(steps) = self.steps else { return HashMap::new() };
        let standings = self.standings(Standing { query: 0, column: Some(column), ordered: None, valued: false });
        let ends = unrepeated(standings.next.iter().flatten().filter_map(|(_, next)| next.ok()));
        let paths = ends.map(|end| {
            let mut ways = Vec::new();
            standings.list(0, end, &standings.leading(end, &HashSet::new()), &mut Vec::new(), &mut ways);
            let paths = ways.iter().map(|way| self.path(way, &standings, steps));
            // A way that crosses no step has no path.
            (end, (ways.len() <= LISTED).then(|| paths.filter(|path| !path.is_empty()).collect()))
        });
        paths.collect()
    }

    /// The standings that the ways from `start` go through.
    pub fn standings(&self, start: Standing) -> Standings {
        let (mut all, mut next, mut indices) = (vec![start], Vec::new(), HashMap::from([(start, 0)]));
        while let Some(standing) = all.get(next.len()) {
            let after = self.next(*standing).into_iter().map(|(kind, read)| {
                let index = |standing| {
                    *indices.entry(standing).or_insert_with(|| {
                        all.push(standing);
                        all.len() - 1
                    })
                };
                (kind, read.map_err(index))
            });
            next.push(after.collect());
        }
        let after = |next: &Vec<(Kind, Result<usize, usize>)>| next.iter().filter_map(|(_, next)| next.err()).collect();
        let looped = Search::cycles(&next.iter().map(after).collect::<Vec<_>>()).into_iter().flatten().collect();
        let mut before: HashMap<Result<usize, usize>, Vec<(usize, usize)>> = HashMap::new();
        for (standing, next) in next.iter().enumerate() {
            next.iter().enumerate().for_each(|(at, (_, read))| before.entry(*read).or_default().push((standing, at)));
        }
        Standings { all, next, before, looped }
    }

    /// The path of `way`, which goes through some of `standings`: a hop for each that is in a step, the last first,
    /// with the kinds of those after it that are in none.
    pub fn path(&self, way: &[(usize, Kind)], standings: &Standings, steps: &[Option<usize>]) -> Vec<Hop> {
        let mut path: Vec<Hop> = Vec::new();
        for (left, kind) in way {
            let left = standings.all[*left];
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
    /// index, or another standing. The rows of a source go with the column that is read of it, where one
    /// is: a clause reads the values alone of the columns of the sources, as an order does, whose keys are read
    /// with the kind of what reads it.
    fn next(&self, standing: Standing) -> Vec<(Kind, Result<usize, Standing>)> {
        let mut found = Vec::new();
        if let Some(kind) = standing.ordered {
            for deciding in self.uses.decided(Used::Order(standing.query)) {
                let uses: Vec<Use> = deciding.uses.iter().map(|used| used.after(kind)).collect();
                self.go(&uses, true, &uses, &mut found);
            }
        }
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
        unrepeated(found).collect()
    }

    /// Adds to `found` where `uses` go, but for the rows of a query of which `beside`, read with them,
    /// read a column; to their values alone where they are `valued`, unless they read the rows too.
    fn go(&self, uses: &[Use], valued: bool, beside: &[Use], found: &mut Vec<(Kind, Result<usize, Standing>)>) {
        let read: HashSet<usize> = beside.iter().filter_map(|other| other.read.query()).collect();
        for used in uses {
            let next = match used.read {
                Used::End(end) => Ok(end),
                Used::Rows(query) if !read.contains(&query) => {
                    Err(Standing { query, column: None, ordered: None, valued: false })
                }
                Used::Order(query) => Err(Standing { query, column: None, ordered: Some(used.kind), valued: true }),
                Used::Column(query, column) => {
                    let valued = valued && !uses.contains(&Use::rows(query));
                    Err(Standing { query, column: Some(column), ordered: None, valued })
                }
                Used::Rows(_) | Used::Gap(_) => continue,
            };
            found.push((used.kind, next));
        }
    }
}
