//! One shard's part of an index: the objects by their key. It lives in memory and is made again at each start.

use std::collections::{HashMap, VecDeque};

use crate::id::ObjectId;

/// C++'s `kMaxIndexKey`.
pub const MAX_KEY: usize = 256;

#[derive(Default)]
pub struct Index {
    ids: HashMap<Box<[u8]>, Vec<ObjectId>>,
    /// The LSN that last took an object from a key. Until it is durable, an answer without the object waits (AFR-R-36).
    taken: HashMap<Box<[u8]>, u64>,
    /// `taken` in log order.
    order: VecDeque<(u64, Box<[u8]>)>,
}

impl Index {
    /// An empty key is not in the index.
    pub fn insert(&mut self, key: &[u8], id: ObjectId) {
        if !key.is_empty() {
            self.ids.entry(key.into()).or_default().push(id);
        }
    }

    /// `lsn`: what a lookup has to wait for; 0 if nothing.
    pub fn remove(&mut self, key: &[u8], id: ObjectId, lsn: u64) {
        let Some(ids) = self.ids.get_mut(key) else { return };
        ids.retain(|&i| i != id);
        if ids.is_empty() {
            self.ids.remove(key);
        }
        if lsn != 0 {
            self.taken.insert(key.into(), lsn);
            self.order.push_back((lsn, key.into()));
        }
    }

    /// The objects with that key, and the LSN of the last change that took one away.
    pub fn find(&self, key: &[u8]) -> (&[ObjectId], u64) {
        (self.ids.get(key).map_or(&[], Vec::as_slice), self.taken.get(key).copied().unwrap_or(0))
    }

    /// The log is durable up to `lsn`.
    pub fn settle(&mut self, lsn: u64) {
        while self.order.front().is_some_and(|(at, _)| *at <= lsn) {
            let (at, key) = self.order.pop_front().unwrap();
            if self.taken.get(&key) == Some(&at) {
                self.taken.remove(&key);
            }
        }
    }

    /// Keys whose last removal is not durable.
    pub fn pending(&self) -> usize {
        self.taken.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key taken from twice: only the later record settles it.
    #[test]
    fn an_older_removal_settles_nothing_newer() {
        let mut index = Index::default();
        for (n, lsn) in [(1, 5), (2, 9)] {
            index.insert(b"k", ObjectId::new(1, n));
            index.remove(b"k", ObjectId::new(1, n), lsn);
        }
        for (durable, waits) in [(4, 9), (5, 9), (8, 9), (9, 0)] {
            index.settle(durable);
            assert_eq!(index.find(b"k"), (&[][..], waits), "durable up to {durable}");
        }
        assert_eq!(index.pending(), 0);
    }
}
