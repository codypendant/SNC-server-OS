use crate::id::ObjectId;
use crate::{account, session, slot};

/// Wire values match the C++ engine's `snc::Status` (include/snc/types.h).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u16)]
pub enum Status {
    Ok = 0,
    NotFound = 1,
    TypeMismatch = 2,
    UnknownOp = 3,
    BadArgs = 4,
    VersionConflict = 5,
    App = 6,
    TooLarge = 7,
    Overloaded = 9,
    Standby = 11,
    /// A standby that serves reads has no leave from its primary now.
    Stale = 12,
    ReplayedOld = 13,
    NotOwner = 14,
    /// Another group's, by this node's map.
    Moved = 16,
    /// This primary was replaced while the answer waited for its standby: the request may have taken effect or not.
    Fenced = 17,
    /// This node's by its map, but nothing here shows that all of it has arrived.
    Migrating = 18,
    /// Of a move: the other group's IDs are not from the same lease blocks.
    Lineage = 19,
    SessionExpired = 20,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reject {
    BadArgs,
    TooLarge,
    App(u16),
}

/// What an op may do, in its signature: a read gets the payload shared, so it cannot change it.
pub enum Apply {
    Read(fn(payload: &[u8], args: &[u8], result: &mut Vec<u8>)),
    Mutate(fn(payload: &mut [u8], args: &[u8], result: &mut Vec<u8>)),
    Create(fn(payload: &mut [u8], args: &[u8])),
    Delete,
    Pair(Pair),
    /// Runs only as a follow-up of `source`, and may send one back there.
    Reply(fn(source: ObjectId, payload: &mut Vec<u8>, args: [u64; 2]) -> Option<FollowUp>),
    /// As `Reply`, but it logs nothing and sends nothing: a lost one is asked for again after a start.
    Unlogged(fn(source: ObjectId, payload: &mut Vec<u8>, args: [u64; 2])),
}

/// A change that takes in a second object if its shard owns that too, in one atomic group. If not, it may send a
/// follow-up there.
pub struct Pair {
    pub second: fn(args: &[u8]) -> Option<ObjectId>,
    /// After the op's own `validate`.
    #[allow(clippy::type_complexity)]
    pub validate: fn(payload: &[u8], second: Option<&[u8]>, args: &[u8]) -> Result<(), Reject>,
    /// `version`: the one this change makes.
    #[allow(clippy::type_complexity)]
    pub apply: fn(
        version: u64,
        payload: &mut Vec<u8>,
        second: Option<&mut [u8]>,
        args: &[u8],
        result: &mut Vec<u8>,
    ) -> Option<FollowUp>,
}

/// An op for another object to run once the change that sent it is durable (docs/TRANSFERS.md).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FollowUp {
    pub op: u32,
    /// Runs on the sender, with the same arguments, if there is no such object; 0: nothing does.
    pub fail_op: u32,
    /// Bytes of `args` that are its arguments: exactly what the op takes, or it is refused.
    pub len: u8,
    pub args: [u64; 2],
}

/// Two phases (spec D5). `validate` also gets the payload shared; `apply` cannot fail once
/// `validate` accepted.
pub struct OpDesc {
    pub op_id: u32,
    pub name: &'static str,
    pub max_args: usize,
    pub max_result: usize,
    pub validate: fn(payload: &[u8], args: &[u8]) -> Result<(), Reject>,
    pub apply: Apply,
}

type KeyOf = fn(payload: &[u8]) -> &[u8];

pub struct TypeDesc {
    pub type_id: u32,
    pub schema_ver: u16,
    pub initial_size: usize,
    /// Largest payload.
    pub max_size: usize,
    pub check: fn(payload: &[u8]) -> bool,
    pub create_op: u32,
    pub delete_op: Option<u32>,
    pub ops: &'static [OpDesc],
    /// Its index, at most one type's yet: the index's ID, and an object's key in it.
    pub index: Option<(u32, KeyOf)>,
    /// What an object has unfinished, to be sent again after a start.
    pub resume: fn(&[u8]) -> Vec<(ObjectId, FollowUp)>,
}

impl TypeDesc {
    /// The key of an object in the index; empty: it is not in one.
    pub fn key<'a>(&self, payload: &'a [u8]) -> &'a [u8] {
        self.index.map_or(&[], |(_, key)| key(payload))
    }

    pub fn op(&self, op_id: u32) -> Option<&'static OpDesc> {
        self.ops.iter().find(|o| o.op_id == op_id)
    }
}

static TYPES: &[&TypeDesc] = &[&account::TYPE, &session::TYPE, &slot::TYPE];

/// Types below it are the runtime's own: no client makes, changes or deletes one.
pub const FIRST_USER_TYPE: u32 = 256;

/// The type list of every checkpoint: ID, schema version and name. C++ refuses one that names a type otherwise.
pub const CATALOG: [(u32, u16, &str); 3] =
    [(account::TYPE_ID, 1, "Account"), (session::TYPE_ID, 1, "System.Session"), (slot::TYPE_ID, 1, "System.SlotState")];

/// The largest record any type can have.
pub fn largest_record() -> usize {
    TYPES.iter().map(|t| crate::wal::record_size(t.max_size)).max().unwrap()
}

pub fn is_read(op_id: u32) -> bool {
    op_desc(op_id).is_some_and(|(_, op)| matches!(op.apply, Apply::Read(_)))
}

/// Whether it changes an object that exists.
pub fn is_mutation(op_id: u32) -> bool {
    op_desc(op_id).is_some_and(|(_, op)| !matches!(op.apply, Apply::Read(_) | Apply::Create(_) | Apply::Delete))
}

pub fn is_index(id: u32) -> bool {
    TYPES.iter().any(|t| t.index.is_some_and(|i| i.0 == id))
}

pub fn type_desc(type_id: u32) -> Option<&'static TypeDesc> {
    TYPES.iter().copied().find(|t| t.type_id == type_id)
}

pub fn op_desc(op_id: u32) -> Option<(&'static TypeDesc, &'static OpDesc)> {
    TYPES.iter().find_map(|t| t.op(op_id).map(|o| (*t, o)))
}
