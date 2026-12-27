// SPDX-License-Identifier: EUPL-1.2
//! The lineage of several writes: the edges of all of them joined, and the walk over those edges
//! from a column.

use std::collections::hash_map::{Entry, HashMap};
use std::collections::{HashSet, VecDeque};

use crate::shared::end::End;
use crate::shared::name::{Name, RelationName};
use crate::shared::search::Search;
use crate::shared::text::{grouped, unrepeated};

/// The edges of `writes`, one per pair of ends, whose kinds are of `K`, in the order in which the
/// first is kept, and whether one of a kind bears a value; and what may hide an edge of them, each an `H`, which a
/// walk hands back.
pub struct Lineage<'w, K, H> {
    writes: Vec<Filling<'w>>,
    bears: fn(K) -> bool,
    edges: Vec<Joined<'w, K>>,
    /// The index of the edge of each pair of ends.
    found: HashMap<(&'w End, &'w End), usize>,
    /// The writes that mention each column, by their ids.
    mentions: HashMap<&'w End, Vec<&'w str>>,
    hiding: Vec<(Hides<'w>, H)>,
}

/// A write of a lineage: its id, the relation that it fills, whether it replaces it, and those that it reads, or whose
/// columns it may name; and whether it reads what nobody can name, which may be any relation.
pub struct Filling<'w> {
    pub id: &'w str,
    pub target: &'w RelationName,
    pub replaces: bool,
    pub reads: Vec<&'w RelationName>,
    pub may_read_any: bool,
}

/// An edge of a lineage: its ends; its kind, the first of those of the writes that give it; and the
/// ids of these writes.
pub struct Joined<'w, K> {
    pub parent: &'w End,
    pub child: &'w End,
    pub kind: K,
    pub writes: Vec<&'w str>,
}

impl<K> Joined<'_, K> {
    /// Its ends, the one that a walk comes from first: the child for a walk `upstream`.
    pub fn ends(&self, upstream: bool) -> (&End, &End) {
        if upstream { (self.child, self.parent) } else { (self.parent, self.child) }
    }

    /// The relations of its ends, the child's first.
    pub fn relations(&self) -> [&RelationName; 2] {
        [&self.child.relation, &self.parent.relation]
    }
}

/// The walks of which a thing may hide an edge.
pub enum Hides<'w> {
    /// Those that meet the write at this index; upstream, of a thing that concerns one column of
    /// the write's target, those that meet this column.
    Write(usize, Option<&'w Name>),
    /// Those that have this relation on their way.
    Relation(&'w RelationName),
    /// All.
    Every,
}

/// Where a walk begins: at a column of a relation; at every column of a relation, those that edges
/// join; or at a column of a step of the write at this index, by the edges of that write whose paths
/// go through it.
pub enum Origin<'w, K> {
    Column(&'w End),
    Relation(&'w RelationName),
    Step(usize, Vec<Joined<'w, K>>),
}

/// A walk over a lineage: each edge that it follows, with the depth of its first reaching; what [`Lineage::away`] gives
/// of them; the cycles among the columns that it meets; what [`Lineage::mentioned`] and [`Lineage::needing`] give, for
/// one downstream; what may hide an edge of it; and what one that stops at a depth leaves out.
pub struct Walk<'l, K, H> {
    pub edges: Vec<(&'l Joined<'l, K>, usize)>,
    pub away: HashMap<&'l End, usize>,
    pub cycles: Vec<Vec<&'l End>>,
    pub mentions: Vec<(bool, &'l End, &'l [&'l str])>,
    pub needing: Vec<&'l str>,
    pub hiding: Vec<&'l H>,
    pub further: Further<'l, K>,
}

/// What a walk that stops at a depth leaves out: these edges, as [`Walk`] gives them; how many things that may
/// hide one; and the relations that only these edges join.
pub struct Further<'l, K> {
    pub edges: Vec<(&'l Joined<'l, K>, usize)>,
    pub hiding: usize,
    pub relations: Vec<&'l RelationName>,
}

/// What nothing in a lineage uses, among what its writes fill: the final relations, that no other write reads; and,
/// of the others, the columns from which no edges lead to one of these relations: those that no write
/// mentions; those that one does; and those of which a gap or a refusal may hide a use.
pub struct Unused<'w> {
    pub relations: Vec<&'w RelationName>,
    pub unmentioned: Vec<End>,
    pub mentioned: Vec<End>,
    pub untold: Vec<End>,
}

impl<'l, K, H> Walk<'l, K, H> {
    /// The walk as it stops at `depth`, from `columns`, those that it meets, each with its depth.
    pub fn up_to(mut self, depth: usize, columns: &[(&'l End, usize)]) -> Walk<'l, K, H> {
        (self.edges, self.further.edges) = self.edges.into_iter().partition(|(_, at)| *at <= depth);
        let near: HashSet<&End> = columns.iter().filter(|(_, at)| *at <= depth).map(|(end, _)| *end).collect();
        self.cycles.retain(|cycle| cycle.iter().any(|end| near.contains(end)));
        let known: HashSet<&RelationName> = near.iter().map(|end| &end.relation).collect();
        let relations = unrepeated(columns.iter().map(|(end, _)| &end.relation));
        self.further.relations = relations.filter(|relation| !known.contains(relation)).collect();
        self
    }
}

/// The way of a walk, `upstream` or not: the columns that it goes on from, the first one included;
/// their relations, which are on the way; the relation all of whose columns it is from, if any; and
/// the write of the step that it is from, if any.
pub struct Way<'l> {
    columns: HashSet<(&'l RelationName, &'l Name)>,
    relations: HashSet<&'l RelationName>,
    whole: Option<&'l RelationName>,
    step: Option<usize>,
    upstream: bool,
}

impl<'l> Way<'l> {
    /// The way of a walk from `origin` that goes on from `columns`, `upstream` or not. The children of
    /// the edges that a step gives are met with its write, without their relation, that write's
    /// target, being on the way upstream.
    pub fn of<K>(columns: Vec<&'l End>, origin: &'l Origin<K>, upstream: bool) -> Way<'l> {
        let (whole, step, first) = match origin {
            Origin::Column(_) => (None, None, [].as_slice()),
            Origin::Relation(relation) => (Some(*relation), None, [].as_slice()),
            Origin::Step(write, first) => (None, Some(*write), first.as_slice()),
        };
        let relations = columns.iter().map(|column| &column.relation).chain(whole).collect();
        let columns = columns.into_iter().chain(first.iter().map(|edge| edge.child));
        Way { columns: columns.map(|end| (&end.relation, &end.column)).collect(), relations, whole, step, upstream }
    }

    /// Whether `write`, the one at `at`, is met: it fills a relation on the way, or, downstream,
    /// may read one, or it is the write of the step that the walk is from.
    pub fn meets(&self, at: usize, write: &Filling) -> bool {
        let read = || write.may_read_any || write.reads.iter().any(|relation| self.relations.contains(relation));
        self.step == Some(at) || if self.upstream { self.relations.contains(write.target) } else { read() }
    }

    /// Whether a thing that bears on the walks of `hides` may hide an edge of this one, which meets
    /// the writes that `met` gives, each by its target: anything of such a write downstream, since
    /// the column that it leaves out may be read there; upstream, what concerns the whole write, a
    /// column that the walk goes on from, or any column of the relation that the walk is from.
    pub fn hidden_by(&self, hides: &Hides, met: &[Option<&RelationName>]) -> bool {
        match hides {
            Hides::Every => true,
            Hides::Relation(relation) => self.relations.contains(relation),
            Hides::Write(at, column) => met[*at].is_some_and(|target| {
                let all = !self.upstream || self.whole == Some(target);
                all || column.is_none_or(|column| self.columns.contains(&(target, column)))
            }),
        }
    }
}

impl<'w, K: Copy + Ord, H> Lineage<'w, K, H> {
    /// The lineage of `writes`, none of whose edges is joined yet, `bears` telling the kinds of those that bear a
    /// value.
    pub fn of(writes: Vec<Filling<'w>>, bears: fn(K) -> bool) -> Lineage<'w, K, H> {
        let (found, mentions) = (HashMap::new(), HashMap::new());
        Lineage { writes, bears, edges: Vec::new(), found, mentions, hiding: Vec::new() }
    }

    /// Joins the edge of the write at `write` from `parent` to `child`, of `kind`: where several
    /// writes give one pair of ends, one edge is kept, of the first kind, with all these writes.
    pub fn join(&mut self, write: usize, (parent, child): (&'w End, &'w End), kind: K) {
        let at = *self.found.entry((parent, child)).or_insert(self.edges.len());
        if at == self.edges.len() {
            self.edges.push(Joined { parent, child, kind, writes: Vec::new() });
        }
        let known = &mut self.edges[at];
        known.kind = known.kind.min(kind);
        known.writes.push(self.writes[write].id);
    }

    /// Records that the write at `write` mentions `column`.
    pub fn mention(&mut self, write: usize, column: &'w End) {
        self.mentions.entry(column).or_default().push(self.writes[write].id);
    }

    /// Keeps `what`, which may hide an edge of the walks that `hides` says.
    pub fn hide(&mut self, hides: Hides<'w>, what: H) {
        self.hiding.push((hides, what));
    }

    /// The relations that a write reads, but to fill them again, each with whether a gap or a refusal may hide the use
    /// of a column of it: that of a write that reads it, or that reads what nobody can name.
    pub fn read(&self) -> HashMap<&'w RelationName, bool> {
        let hiding = self.hiding.iter().filter_map(|(hides, _)| match hides {
            Hides::Write(at, _) => Some(&self.writes[*at]),
            Hides::Relation(_) | Hides::Every => None,
        });
        let any = hiding.clone().any(|write| write.may_read_any);
        let doubted: HashSet<&RelationName> = hiding.flat_map(|write| write.reads.iter().copied()).collect();
        let others = |write: &Filling<'w>| {
            let target = write.target;
            write.reads.clone().into_iter().filter(move |relation| *relation != target)
        };
        self.writes.iter().flat_map(others).map(|relation| (relation, any || doubted.contains(relation))).collect()
    }

    /// What nothing in the lineage uses, `columns` giving those of a relation.
    pub fn unused(&self, columns: impl Fn(&'w RelationName) -> Vec<End>) -> Unused<'w> {
        let read = self.read();
        let filled = unrepeated(self.writes.iter().map(|write| write.target));
        let (others, relations): (Vec<_>, Vec<_>) = filled.partition(|relation| read.contains_key(relation));
        let (doubted, sure): (Vec<_>, Vec<_>) = others.into_iter().partition(|relation| read[relation]);
        let ends = |relations: &Vec<&'w RelationName>| -> Vec<End> {
            relations.iter().flat_map(|relation| columns(relation)).collect()
        };
        let [last, sure, doubted] = [&relations, &sure, &doubted].map(ends);
        let (used, hidden) = (self.leading(&last), self.leading(&doubted));
        let idle = sure.iter().chain(&doubted).filter(|end| !used.contains(end)).cloned();
        let (untold, told): (Vec<End>, Vec<End>) = idle.partition(|end| hidden.contains(end));
        let (mentioned, unmentioned) = told.into_iter().partition(|end| self.mentions.contains_key(end));
        Unused { relations, unmentioned, mentioned, untold }
    }

    /// The writes, by their ids, that no longer run once what a walk is from, `origin`, is dropped, where that is a
    /// whole relation: those that read it, or that fill it and do not replace it.
    pub fn needing(&self, origin: &Origin<K>) -> Vec<&'w str> {
        let Origin::Relation(relation) = origin else { return Vec::new() };
        let fills = |write: &Filling| !write.replaces && write.target == *relation;
        let writes = self.writes.iter().filter(|write| write.reads.contains(relation) || fills(write));
        writes.map(|write| write.id).collect()
    }

    /// Of `columns`, those that a walk downstream from `origin` meets without a depth, each that a write mentions, with
    /// whether the walk is from it, and with these writes, by their ids: where the walk is from, and what the value of
    /// this reaches, as `away` says.
    pub fn mentioned<'l>(
        &'l self,
        origin: &Origin<K>,
        columns: &[(&'l End, usize)],
        away: &HashMap<&End, usize>,
    ) -> Vec<(bool, &'l End, &'l [&'l str])> {
        let own = |end: &End| match origin {
            Origin::Column(from) => end == *from,
            Origin::Relation(relation) => end.relation == **relation,
            Origin::Step(..) => false,
        };
        let mentions = columns.iter().filter_map(|(end, _)| Some((own(end), *end, &self.mentions.get(end)?[..])));
        mentions.filter(|(own, end, _)| *own || away.contains_key(end)).collect()
    }

    /// Each column that the first of `edges`, those of a walk, leave, or that edges which bear a value join to one,
    /// with the fewest such edges between the two. A walk gives it without its depth, so that it calls no column one
    /// that only rows lead to where a longer way bears its value.
    pub fn away<'l>(&self, edges: &[(&'l Joined<'l, K>, usize)], upstream: bool) -> HashMap<&'l End, usize> {
        let first = edges.iter().filter(|(_, depth)| *depth == 1).map(|(edge, _)| (edge.ends(upstream).0, 0));
        let mut next: VecDeque<(&End, usize)> = first.collect();
        let bearing = edges.iter().map(|(edge, _)| *edge).filter(|edge| (self.bears)(edge.kind));
        let bearing = grouped(bearing, |edge| edge.ends(upstream).0);
        let bearing: HashMap<&End, Vec<&Joined<K>>> = bearing.into_iter().collect();
        let mut away = HashMap::new();
        while let Some((column, distance)) = next.pop_front() {
            if let Entry::Vacant(nearest) = away.entry(column) {
                nearest.insert(distance);
                let edges = bearing.get(column).into_iter().flatten();
                next.extend(edges.map(|edge| (edge.ends(upstream).1, distance + 1)));
            }
        }
        away
    }

    /// The columns of `ends`, and each from which edges lead to one of them, one after another.
    pub fn leading<'l>(&'l self, ends: &'l [End]) -> HashSet<&'l End> {
        let ends = unrepeated(ends).map(|end| (end, 0)).collect();
        self.search(ends, true).1.into_iter().map(|(end, _)| end).collect()
    }

    /// Whether the column `end` is an end of an edge.
    pub fn joins(&self, end: &End) -> bool {
        self.edges.iter().any(|edge| edge.parent == end || edge.child == end)
    }

    /// The walk from `origin`, upstream, from children to parents, or downstream: each column
    /// once, breadth first, each edge at the depth of its first reaching, up to `depth` if any, with
    /// what may hide an edge of it, as [`Way::hidden_by`] says. From a step's column, the walk takes at
    /// depth 1 the edges that go through it, then goes on from their parents upstream, or their
    /// children downstream.
    pub fn walk<'l>(&'l self, origin: &'l Origin<'l, K>, upstream: bool, depth: Option<usize>) -> Walk<'l, K, H> {
        let (first, start) = self.begun(origin, upstream);
        let (mut walk, columns) = self.search(start, upstream);
        walk.edges.splice(0..0, first.iter().map(|edge| (edge, 1)));
        walk.away = self.away(&walk.edges, upstream);
        // Up to a depth, the walk goes on from the columns before it, and meets those at it.
        let depth = depth.unwrap_or(usize::MAX);
        let mut walk = walk.up_to(depth, &columns);
        let before = |depth: usize| -> Vec<&End> {
            columns.iter().filter(move |(_, at)| *at < depth).map(|(end, _)| *end).collect()
        };
        if !upstream {
            walk.mentions = self.mentioned(origin, &columns, &walk.away);
            walk.needing = self.needing(origin);
        }
        walk.hiding = self.hiding_of(&Way::of(before(depth), origin, upstream));
        walk.further.hiding = self.hiding_of(&Way::of(before(usize::MAX), origin, upstream)).len() - walk.hiding.len();
        walk
    }

    /// What may hide an edge of a walk whose way is `way`.
    pub fn hiding_of(&self, way: &Way) -> Vec<&H> {
        let writes = self.writes.iter().enumerate();
        let met: Vec<_> = writes.map(|(at, write)| way.meets(at, write).then_some(write.target)).collect();
        let hiding = self.hiding.iter().filter(|(hides, _)| way.hidden_by(hides, &met));
        hiding.map(|(_, what)| what).collect()
    }

    /// Where a walk from `origin` begins: the edges that it takes first, those of a step; and the
    /// columns that it goes on from, each with its depth.
    pub fn begun<'l>(
        &'l self,
        origin: &'l Origin<'l, K>,
        upstream: bool,
    ) -> (&'l [Joined<'l, K>], Vec<(&'l End, usize)>) {
        match origin {
            Origin::Column(end) => (&[], vec![(*end, 0)]),
            Origin::Relation(relation) => {
                let mut mentioned: Vec<&End> = self.mentions.keys().copied().collect();
                mentioned.sort_by_cached_key(|end| end.key());
                let ends = self.edges.iter().map(|edge| edge.ends(upstream).0).chain(mentioned);
                let ends = unrepeated(ends.filter(|end| end.relation == **relation));
                (&[], ends.map(|end| (end, 0)).collect())
            }
            Origin::Step(_, first) => {
                let ends = unrepeated(first.iter().map(|edge| edge.ends(upstream).1));
                (first, ends.map(|end| (end, 1)).collect())
            }
        }
    }

    /// The whole lineage as a walk from every child of its edges, upstream, each edge at depth 1,
    /// with everything that may hide one.
    pub fn whole(&self) -> Walk<'_, K, H> {
        let children = unrepeated(self.edges.iter().map(|edge| (edge.child, 0)));
        let (walk, _) = self.search(children.collect(), true);
        let away = self.away(&walk.edges, true);
        Walk { away, hiding: self.hiding.iter().map(|(_, what)| what).collect(), ..walk }
    }

    /// The walk that goes on from `start`, columns with their depths, as [`Lineage::walk`] goes,
    /// its edges and its cycles alone; and the columns that it meets, those of `start`
    /// first, each with its depth.
    fn search<'l>(&'l self, start: Vec<(&'l End, usize)>, upstream: bool) -> (Walk<'l, K, H>, Vec<(&'l End, usize)>) {
        let mut next: HashMap<&End, Vec<usize>> = HashMap::new();
        for (at, edge) in self.edges.iter().enumerate() {
            next.entry(edge.ends(upstream).0).or_default().push(at);
        }
        // The columns in the order of their reaching, each with its depth, and the columns
        // that each reaches.
        let mut indices: HashMap<&End, usize> =
            start.iter().enumerate().map(|(at, (column, _))| (*column, at)).collect();
        let (mut columns, mut reaches, mut edges) = (start, vec![Vec::new(); indices.len()], Vec::new());
        let mut at = 0;
        while let Some(&(column, depth)) = columns.get(at) {
            for &edge in next.get(column).into_iter().flatten() {
                let (edge, reached) = (&self.edges[edge], self.edges[edge].ends(upstream).1);
                let index = *indices.entry(reached).or_insert(columns.len());
                if index == columns.len() {
                    columns.push((reached, depth + 1));
                    reaches.push(Vec::new());
                }
                reaches[at].push(index);
                edges.push((edge, depth + 1));
            }
            at += 1;
        }
        let cycles = Search::cycles(&reaches).into_iter();
        let cycles = cycles.map(|members| members.into_iter().map(|at| columns[at].0).collect()).collect();
        let further = Further { edges: Vec::new(), hiding: 0, relations: Vec::new() };
        let (away, mentions, needing, hiding) = (HashMap::new(), Vec::new(), Vec::new(), Vec::new());
        (Walk { edges, away, cycles, mentions, needing, hiding, further }, columns)
    }
}
