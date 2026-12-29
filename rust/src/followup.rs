//! Follow-ups on their way (docs/TRANSFERS.md): what one object's change has another object run. They are not logged;
//! whatever must survive a crash is in the objects.

use std::collections::VecDeque;
use std::mem::take;

use crate::id::ObjectId;
use crate::shard::owner;
use crate::types::FollowUp;

/// A follow-up from `source` to `target`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Item {
    pub(crate) source: ObjectId,
    pub(crate) target: ObjectId,
    pub(crate) what: FollowUp,
}

impl Item {
    pub fn target(&self) -> ObjectId {
        self.target
    }
}

/// Between two objects they keep the order they were sent in.
pub struct FollowUps {
    me: u16,
    /// What each shard may have now.
    ready: Vec<Vec<Item>>,
    /// The rest, with the LSN each waits for, in log order.
    waiting: VecDeque<(u64, Item)>,
}

impl FollowUps {
    pub fn new(me: u16, shards: u16) -> FollowUps {
        FollowUps { me, ready: vec![Vec::new(); shards.into()], waiting: VecDeque::new() }
    }

    /// `lsn`: the record it reflects; `durable`: how far the log is. One for this shard need not wait: its record comes
    /// later in the same log, so it never survives without the one before.
    pub fn send(&mut self, i: Item, lsn: u64, durable: u64) {
        let to = self.owner(&i);
        if to == self.me || lsn <= durable {
            self.ready[usize::from(to)].push(i);
        } else {
            // A refund reflects an older record than what is queued.
            let lsn = self.waiting.back().map_or(lsn, |last| lsn.max(last.0));
            self.waiting.push_back((lsn, i));
        }
    }

    /// The log is durable up to `lsn`.
    pub fn settle(&mut self, lsn: u64) {
        while self.waiting.front().is_some_and(|(at, _)| *at <= lsn) {
            let (_, i) = self.waiting.pop_front().unwrap();
            let to = self.owner(&i);
            self.ready[usize::from(to)].push(i);
        }
    }

    fn owner(&self, i: &Item) -> u16 {
        owner(i.target, self.ready.len() as u16)
    }

    pub fn take(&mut self, shard: u16) -> Vec<Item> {
        take(&mut self.ready[usize::from(shard)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: u64) -> Item {
        let target = (n..).map(|n| ObjectId::new(1, n)).find(|&id| owner(id, 2) == 1).unwrap();
        Item { source: ObjectId::new(2, n), target, what: FollowUp { op: 1, fail_op: 0, args: [n; 2] } }
    }

    /// A refund decided on an old record, sent behind an answer with a newer one, leaves behind it.
    #[test]
    fn a_refund_keeps_its_place_behind_earlier_ones() {
        let mut q = FollowUps::new(0, 2);
        q.send(item(1), 9, 3);
        q.send(item(2), 5, 3);
        q.send(item(3), 10, 3);
        for (durable, leave) in [(8, vec![]), (9, vec![item(1), item(2)]), (10, vec![item(3)])] {
            q.settle(durable);
            assert_eq!(q.take(1), leave, "durable up to {durable}");
        }
        q.send(item(4), 10, 10);
        assert_eq!(q.take(1), [item(4)]);
    }
}
