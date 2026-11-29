//! The largest files of a scanned tree.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::scan::{Node, Tree};

/// Ids of the `limit` largest files that `accept` lets through, largest
/// first. Links are never listed: their size belongs to their target.
pub fn largest_files(tree: &Tree, limit: usize, accept: impl Fn(&Node) -> bool) -> Vec<u32> {
    largest_files_below(tree, 0, limit, accept)
}

/// Like [`largest_files`], limited to the files at or below directory
/// `top`. An id that does not exist yields nothing.
pub fn largest_files_below(tree: &Tree, top: u32, limit: usize, accept: impl Fn(&Node) -> bool) -> Vec<u32> {
    if limit == 0 || top as usize >= tree.len() {
        return Vec::new();
    }
    // A min-heap of the best candidates so far; ties are settled by id so
    // that the result does not depend on the order of the scan.
    let mut heap: BinaryHeap<Reverse<(u64, Reverse<u32>)>> = BinaryHeap::with_capacity(limit + 1);
    let mut pending = vec![top];
    while let Some(id) = pending.pop() {
        let node = tree.node(id);
        if node.is_link() {
            continue;
        }
        if node.is_dir() {
            pending.extend_from_slice(tree.children(id));
            continue;
        }
        if node.size == 0 || !accept(node) {
            continue;
        }
        let item = Reverse((node.size, Reverse(id)));
        if heap.len() < limit {
            heap.push(item);
        } else if heap.peek().is_some_and(|smallest| item < *smallest) {
            heap.pop();
            heap.push(item);
        }
    }
    let mut found: Vec<(u64, Reverse<u32>)> = heap.into_iter().map(|Reverse(item)| item).collect();
    found.sort_unstable_by(|a, b| b.cmp(a));
    found.into_iter().map(|(_, Reverse(id))| id).collect()
}
