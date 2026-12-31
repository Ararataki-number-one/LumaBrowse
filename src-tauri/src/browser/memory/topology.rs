//! A short-lived, sorted process table. Only children of the requested roots
//! enter the traversal queue. A newer process cannot be an older one's parent.
use super::{
    native,
    os::{Process, snapshot_process_children},
};
use std::collections::HashSet;

pub(super) struct Topology {
    rows: Vec<Process>,
    pub source: &'static str,
    queue: Vec<Process>,
    seen: HashSet<u32>,
}

impl Topology {
    pub fn snapshot() -> Self {
        if let Some(rows) = native::process_list() {
            Self::new(rows, "basic")
        } else {
            Self::legacy()
        }
    }

    pub fn legacy() -> Self {
        let (roots, children) = snapshot_process_children();
        let mut rows = Vec::with_capacity(roots.len());
        // Toolhelp has no monotonic sequence number. Preserve the former
        // traversal on these systems, including processes with a missing parent.
        let mut remaining = roots;
        for (parent, kids) in children {
            for pid in kids {
                remaining.remove(&pid);
                rows.push(Process {
                    pid,
                    parent,
                    sequence: 0,
                });
            }
        }
        rows.extend(remaining.into_iter().map(|pid| Process {
            pid,
            parent: 0,
            sequence: 0,
        }));
        Self::new(rows, "toolhelp")
    }

    fn new(mut rows: Vec<Process>, source: &'static str) -> Self {
        rows.sort_unstable_by_key(|p| (p.parent, p.pid));
        Self {
            rows,
            source,
            queue: Vec::with_capacity(24),
            seen: HashSet::with_capacity(24),
        }
    }

    pub fn ancestry(&self, pid: u32) -> Option<HashSet<u32>> {
        let mut node = self.rows.iter().find(|p| p.pid == pid)?;
        let mut ancestors = HashSet::new();
        while ancestors.insert(node.pid) {
            let Some(parent) = self.rows.iter().find(|p| p.pid == node.parent) else {
                break;
            };
            if node.sequence != 0 && parent.sequence >= node.sequence {
                break;
            }
            node = parent;
        }
        Some(ancestors)
    }

    pub fn visit(&mut self, root: u32, boundaries: &HashSet<u32>, mut emit: impl FnMut(u32)) {
        if root == 0 || self.seen.contains(&root) {
            return;
        }
        let Some(start) = self.rows.iter().find(|p| p.pid == root) else {
            return;
        };
        self.queue.clear();
        self.queue.push(*start);
        self.seen.insert(root);
        let mut cursor = 0;
        while cursor < self.queue.len() {
            let node = self.queue[cursor];
            cursor += 1;
            emit(node.pid);
            let from = self.rows.partition_point(|p| p.parent < node.pid);
            for child in self.rows[from..]
                .iter()
                .take_while(|p| p.parent == node.pid)
            {
                if child.sequence != 0 && child.sequence <= node.sequence {
                    continue;
                }
                if !boundaries.contains(&child.pid) && self.seen.insert(child.pid) {
                    self.queue.push(*child);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_do_not_overlap_or_absorb_a_reused_pid() {
        let rows = [
            (1, 0, 11),
            (2, 1, 12),
            (3, 1, 13),
            (4, 3, 14),
            (5, 3, 8),
            (6, 3, 15),
            (7, 6, 16),
            (8, 9, 0),
            (9, 8, 0),
        ]
        .into_iter()
        .map(|(pid, parent, sequence)| Process {
            pid,
            parent,
            sequence,
        })
        .collect();
        let mut tree = Topology::new(rows, "test");
        assert_eq!(tree.ancestry(7), Some(HashSet::from([7, 6, 3, 1])));
        assert_eq!(tree.ancestry(5), Some(HashSet::from([5])));
        assert_eq!(tree.ancestry(8), Some(HashSet::from([8, 9])));
        assert_eq!(tree.ancestry(0), None);
        let boundaries = [3, 6].into_iter().collect();
        for (root, expected) in [
            (1, vec![1, 2]),
            (3, vec![3, 4]),
            (6, vec![6, 7]),
            (3, vec![]),
            (8, vec![8, 9]),
            (0, vec![]),
        ] {
            let mut ids = vec![];
            tree.visit(root, &boundaries, |pid| ids.push(pid));
            assert_eq!(ids, expected);
        }
    }
}
