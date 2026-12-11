//! The tree of the mixer's buses as the audio thread walks it: fixed arrays, copied as they are into a command,
//! so that changing the tree never allocates there.

/// The most buses a mixer has.
pub(crate) const MAX_BUSES: usize = 32;

/// The tree of the buses: each bus's parent, and the order that mixes every bus before its parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BusLayout {
    /// How many buses there are: the first `count` entries of the arrays are used.
    count: u8,
    /// Each bus's parent; the root's is itself.
    parents: [u8; MAX_BUSES],
    /// The buses, each before its parent: the root last.
    order: [u8; MAX_BUSES],
}

impl BusLayout {
    /// The layout of buses whose parents are `parents`, by bus, the root's being its own: a valid tree of at most
    /// [`MAX_BUSES`] buses.
    pub(crate) fn from_parents(parents: &[usize]) -> Self {
        debug_assert!(!parents.is_empty() && parents.len() <= MAX_BUSES);
        let depth = |mut bus: usize| {
            let mut depth = 0;
            while parents[bus] != bus {
                bus = parents[bus];
                depth += 1;
            }
            depth
        };
        let mut order: Vec<usize> = (0..parents.len()).collect();
        // Deeper buses first: a bus is always deeper than its parent.
        order.sort_by_key(|&bus| std::cmp::Reverse(depth(bus)));
        let mut layout = Self {
            count: parents.len() as u8,
            parents: [0; MAX_BUSES],
            order: [0; MAX_BUSES],
        };
        for (bus, &parent) in parents.iter().enumerate() {
            layout.parents[bus] = parent as u8;
            layout.order[bus] = order[bus] as u8;
        }
        layout
    }

    /// How many buses there are.
    pub(crate) fn count(&self) -> usize {
        usize::from(self.count)
    }

    /// The bus that goes to the speakers.
    pub(crate) fn root(&self) -> usize {
        usize::from(self.order[self.count() - 1])
    }

    /// The parent of `bus`; the root's is itself.
    pub(crate) fn parent(&self, bus: usize) -> usize {
        usize::from(self.parents[bus])
    }

    /// The buses, each before its parent, the root last.
    pub(crate) fn order(&self) -> impl Iterator<Item = usize> + '_ {
        self.order[..self.count()]
            .iter()
            .map(|&bus| usize::from(bus))
    }
}

impl Default for BusLayout {
    /// One bus, the root.
    fn default() -> Self {
        Self::from_parents(&[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bus_comes_before_its_parent_and_the_root_last() {
        // 0 is the root; 1 and 3 flow into it; 2 flows into 3.
        let layout = BusLayout::from_parents(&[0, 0, 3, 0]);
        let order: Vec<usize> = layout.order().collect();
        let position = |bus| order.iter().position(|&other| other == bus);
        for bus in 1..4 {
            assert!(position(bus) < position(layout.parent(bus)));
        }
        assert_eq!(layout.root(), 0);
        assert_eq!(order.last(), Some(&0));
    }
}
