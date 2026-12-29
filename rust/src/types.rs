use crate::{account, session};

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
    Overloaded = 9,
    ReplayedOld = 13,
    NotOwner = 14,
    SessionExpired = 20,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reject {
    BadArgs,
    App(u16),
}

/// What an op may do, in its signature: a read gets the payload shared, so it cannot change it.
pub enum Apply {
    Read(fn(payload: &[u8], args: &[u8], result: &mut Vec<u8>)),
    Mutate(fn(payload: &mut [u8], args: &[u8], result: &mut Vec<u8>)),
    Create(fn(payload: &mut [u8], args: &[u8])),
    Delete,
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

static TYPES: &[&TypeDesc] = &[&account::TYPE, &session::TYPE];

/// Types below it are the runtime's own: no client makes, changes or deletes one.
pub const FIRST_USER_TYPE: u32 = 256;

/// The type list of every checkpoint: ID, schema version and name. C++ refuses one that names a type otherwise.
/// This build keeps no object of the last one yet.
pub const CATALOG: [(u32, u16, &str); 3] =
    [(account::TYPE_ID, 1, "Account"), (session::TYPE_ID, 1, "System.Session"), (2, 1, "System.SlotState")];

/// The largest record any type can have.
pub fn largest_record() -> usize {
    TYPES.iter().map(|t| crate::wal::record_size(t.max_size)).max().unwrap()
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
