//! What a group knows of a slot that took part in a move (docs/MIGRATION.md): an object of type 2 for each such slot, in
//! the shard that has the slot, logged and copied as any other. A slot without one was here from the start, or never.

use crate::cluster::Arrival;
use crate::types::TypeDesc;

pub const TYPE_ID: u32 = 2;
pub const SIZE: usize = 40;

/// The seal of its move was undone.
const UNSEALED: u16 = 1;

pub static TYPE: TypeDesc = TypeDesc {
    type_id: TYPE_ID,
    schema_ver: 1,
    initial_size: SIZE,
    max_size: SIZE,
    check: |p| p.len() == SIZE && SlotState::decode(p).slot < 4096 && p[2] <= STAGED,
    create_op: 2,
    delete_op: None,
    ops: &[], // only the runtime makes and changes one
    index: None,
    resume: |_| Vec::new(),
};

/// The phases. In the first two the group serves the slot if the map gives it to it.
pub const NONE: u8 = 0;
/// It came here by a move.
pub const ACTIVE: u8 = 1;
/// It is leaving: nothing in it changes any more.
pub const SEALED: u8 = 2;
/// All of it is here, and it is not this group's yet.
pub const STAGED: u8 = 3;
/// Never in a record: the map says that it arrived here, and nothing here proves it.
pub const UNPROVEN: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct SlotState {
    pub slot: u16,
    pub phase: u8,
    /// Sealed: what it was before.
    pub prior: u8,
    /// Sealed: where it goes. Else where it came from.
    pub group: u16,
    pub flags: u16,
    /// The last move that changed this.
    pub by: u64,
    /// The one its move is committed at.
    pub epoch: u64,
    /// Of a sealed or a staged one: its objects, and their digest.
    pub count: u64,
    pub digest: u64,
}

impl SlotState {
    pub fn decode(p: &[u8]) -> SlotState {
        let short = |at: usize| u16::from_le_bytes([p[at], p[at + 1]]);
        let long = |at: usize| u64::from_le_bytes(p[at..at + 8].try_into().unwrap());
        SlotState {
            slot: short(0),
            phase: p[2],
            prior: p[3],
            group: short(4),
            flags: short(6),
            by: long(8),
            epoch: long(16),
            count: long(24),
            digest: long(32),
        }
    }

    pub fn encode(&self) -> [u8; SIZE] {
        let mut p = [0; SIZE];
        p[..2].copy_from_slice(&self.slot.to_le_bytes());
        (p[2], p[3]) = (self.phase, self.prior);
        p[4..6].copy_from_slice(&self.group.to_le_bytes());
        p[6..8].copy_from_slice(&self.flags.to_le_bytes());
        for (at, v) in [self.by, self.epoch, self.count, self.digest].into_iter().enumerate() {
            p[8 + 8 * at..][..8].copy_from_slice(&v.to_le_bytes());
        }
        p
    }

    pub fn unsealed(&self) -> bool {
        self.flags & UNSEALED != 0
    }

    pub fn unseal(&mut self) {
        (self.phase, self.flags) = (self.prior, self.flags | UNSEALED);
    }

    /// Whether what is here is what came by the arrival on record: that very move made it active, or a later one sealed
    /// it, which only a proven slot can be, and was undone (docs/MIGRATION_FAIL_CLOSED.md 4).
    pub fn proves(&self, a: Arrival) -> bool {
        a.by == 0
            || (self.phase == ACTIVE && !self.unsealed() && self.by == a.by)
            || (self.phase <= ACTIVE && self.unsealed() && self.by > a.by)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_move_on_record_or_a_later_seal_undone_proves_a_slot() {
        for phase in NONE..=STAGED {
            for flags in [0, UNSEALED] {
                for by in [6, 7, 8] {
                    let s = SlotState { phase, flags, by, ..SlotState::default() };
                    let want = matches!((phase, flags, by), (ACTIVE, 0, 7) | (NONE | ACTIVE, UNSEALED, 8));
                    assert_eq!(s.proves(Arrival { by: 7, epoch: 3 }), want, "{s:?}");
                    assert!(s.proves(Arrival::default()), "{s:?}");
                }
            }
        }
        assert!(!SlotState::default().proves(Arrival { by: 7, epoch: 3 }), "no record");
    }
}
