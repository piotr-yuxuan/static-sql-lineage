// SPDX-License-Identifier: EUPL-1.2
//! The search for nodes that lead back to themselves.

/// Tarjan's search for the strongly connected components of nodes, such as writes or columns, by
/// `depends`, the nodes that each depends on.
pub struct Search<'a> {
    depends: &'a [Vec<usize>],
    /// Each node's index in the search, none before it is searched, `usize::MAX` once it
    /// is in a component.
    indices: Vec<Option<usize>>,
    searched: usize,
    /// The nodes searched and in no component yet.
    stack: Vec<usize>,
    /// Each node's component.
    component: Vec<usize>,
    /// The components, each after those that it depends on, its nodes in order.
    components: Vec<Vec<usize>>,
}

impl Search<'_> {
    /// The strongly connected components of the nodes by `depends`, the nodes that each
    /// depends on: each node's component, and the components, each after those that it
    /// depends on, its nodes in order.
    pub fn components(depends: &[Vec<usize>]) -> (Vec<usize>, Vec<Vec<usize>>) {
        let count = depends.len();
        let (indices, component) = (vec![None; count], vec![0; count]);
        let mut search = Search { depends, indices, searched: 0, stack: Vec::new(), component, components: Vec::new() };
        for node in 0..count {
            if search.indices[node].is_none() {
                search.connect(node);
            }
        }
        (search.component, search.components)
    }

    /// The cycles of the nodes by `depends`, the nodes that each depends on: the components of more
    /// than one node, or of one that depends on itself.
    pub fn cycles(depends: &[Vec<usize>]) -> Vec<Vec<usize>> {
        let (_, mut cycles) = Search::components(depends);
        cycles.retain(|members| members.len() > 1 || depends[members[0]].contains(&members[0]));
        cycles
    }

    /// Searches from `node`, closing each component that it finds; the lowest index that
    /// it reaches.
    fn connect(&mut self, node: usize) -> usize {
        let (index, depends) = (self.searched, self.depends);
        self.searched += 1;
        self.indices[node] = Some(index);
        self.stack.push(node);
        let mut low = index;
        for &depended in &depends[node] {
            let reached = match self.indices[depended] {
                Some(reached) => reached,
                None => self.connect(depended),
            };
            low = low.min(reached);
        }
        if low == index {
            let at = self.stack.iter().rposition(|&other| other == node).expect("a node searched is stacked");
            let mut members = self.stack.split_off(at);
            members.sort_unstable();
            for &member in &members {
                (self.indices[member], self.component[member]) = (Some(usize::MAX), self.components.len());
            }
            self.components.push(members);
        }
        low
    }
}
