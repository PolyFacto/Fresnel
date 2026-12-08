//! Planning a stage: the order its systems run in, and which must wait for which.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::access::SystemAccess;

/// A system's place in a stage's plan.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Planned {
    /// The system, by the order it was added in.
    pub(super) system: usize,
    /// Positions in the plan of the systems it must wait for, all before its own.
    pub(super) dependencies: Vec<usize>,
}

/// Plans the systems with `accesses` (in the order they were added) under `constraints`, pairs `(first, then)`
/// of systems where `first` runs before `then`.
///
/// The order follows the constraints, and the order of addition otherwise. Each system depends on the earlier
/// systems it conflicts with (one writes what the other reads or writes), and on those its constraints name:
/// two systems run at the same time only if they do not conflict and no constraint orders them. Conflicting
/// systems thus always run in the same order, whichever thread runs them.
///
/// # Panics
///
/// If the constraints form a cycle (which [`Schedule::order`](crate::Schedule::order) prevents).
pub(super) fn plan(accesses: &[&SystemAccess], constraints: &[(usize, usize)]) -> Vec<Planned> {
    let order = constrained_order(accesses.len(), constraints);
    order
        .iter()
        .enumerate()
        .map(|(position, &system)| Planned {
            system,
            dependencies: (0..position)
                .filter(|&earlier_position| {
                    let earlier = order[earlier_position];
                    accesses[earlier].conflict_with(accesses[system]).is_some()
                        || constraints.contains(&(earlier, system))
                })
                .collect(),
        })
        .collect()
}

/// The systems `0..count` sorted so that every constraint's `first` comes before its `then`; systems no
/// constraint orders keep the order they were added in.
fn constrained_order(count: usize, constraints: &[(usize, usize)]) -> Vec<usize> {
    let mut successors = vec![Vec::new(); count];
    let mut remaining_predecessors = vec![0_usize; count];
    for &(first, then) in constraints {
        successors[first].push(then);
        remaining_predecessors[then] += 1;
    }
    // Among the systems whose predecessors are placed, the one added first goes next.
    let mut ready: BinaryHeap<Reverse<usize>> = (0..count)
        .filter(|&system| remaining_predecessors[system] == 0)
        .map(Reverse)
        .collect();
    let mut order = Vec::with_capacity(count);
    while let Some(Reverse(system)) = ready.pop() {
        order.push(system);
        for &successor in &successors[system] {
            remaining_predecessors[successor] -= 1;
            if remaining_predecessors[successor] == 0 {
                ready.push(Reverse(successor));
            }
        }
    }
    assert_eq!(order.len(), count, "ordering constraints form no cycle");
    order
}

/// Whether `to` must run after `from` through `constraints` (pairs `(first, then)`), directly or not.
pub(super) fn reaches(constraints: &[(usize, usize)], from: usize, to: usize) -> bool {
    let mut stack = vec![from];
    let mut visited = vec![from];
    while let Some(system) = stack.pop() {
        if system == to {
            return true;
        }
        for &(_, then) in constraints.iter().filter(|&&(first, _)| first == system) {
            if !visited.contains(&then) {
                visited.push(then);
                stack.push(then);
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::ComponentId;

    /// The access of a system reading the components `read` and writing `written`, by id index.
    fn access(read: &[u32], written: &[u32]) -> SystemAccess {
        let mut access = SystemAccess::default();
        read.iter()
            .for_each(|&id| access.components.add_read(ComponentId::from_index(id)));
        written
            .iter()
            .for_each(|&id| access.components.add_write(ComponentId::from_index(id)));
        access
    }

    /// The plan of systems with `accesses` under `constraints`, as (system, dependencies) pairs.
    fn plan_of(
        accesses: &[SystemAccess],
        constraints: &[(usize, usize)],
    ) -> Vec<(usize, Vec<usize>)> {
        let accesses: Vec<&SystemAccess> = accesses.iter().collect();
        plan(&accesses, constraints)
            .into_iter()
            .map(|planned| (planned.system, planned.dependencies))
            .collect()
    }

    #[test]
    fn systems_that_do_not_conflict_have_no_dependency() {
        let accesses = [access(&[0], &[1]), access(&[0], &[2]), access(&[0, 3], &[])];
        assert_eq!(
            plan_of(&accesses, &[]),
            [(0, vec![]), (1, vec![]), (2, vec![])]
        );
    }

    #[test]
    fn conflicting_systems_depend_on_the_ones_added_before() {
        // 0 writes A; 1 reads A; 2 writes B; 3 writes A and reads B.
        let accesses = [
            access(&[], &[0]),
            access(&[0], &[]),
            access(&[], &[1]),
            access(&[1], &[0]),
        ];
        assert_eq!(
            plan_of(&accesses, &[]),
            [(0, vec![]), (1, vec![0]), (2, vec![]), (3, vec![0, 1, 2])]
        );
    }

    #[test]
    fn constraints_reorder_and_link_systems() {
        // Three independent systems; 2 must run before 0.
        let accesses = [access(&[], &[0]), access(&[], &[1]), access(&[], &[2])];
        assert_eq!(
            plan_of(&accesses, &[(2, 0)]),
            [(1, vec![]), (2, vec![]), (0, vec![1])]
        );
    }

    #[test]
    fn constraints_decide_the_order_of_conflicting_systems() {
        let accesses = [access(&[], &[0]), access(&[0], &[])];
        assert_eq!(plan_of(&accesses, &[(1, 0)]), [(1, vec![]), (0, vec![0])]);
    }

    #[test]
    fn reaches_follows_chains_of_constraints() {
        let constraints = [(0, 1), (1, 2), (3, 0)];
        assert!(reaches(&constraints, 0, 2));
        assert!(reaches(&constraints, 3, 2));
        assert!(!reaches(&constraints, 2, 0));
        assert!(!reaches(&constraints, 1, 3));
    }
}
