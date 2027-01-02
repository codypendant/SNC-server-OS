//! Rust-native SNC engine core, slice 1: one shard that owns objects by 128-bit ObjectID,
//! `execute`, a WAL whose acknowledgements follow durability, and crash recovery.
//! The spec (docs/spec) is authoritative; the C++ engine is the behavioral reference.
#![deny(unsafe_code)]

pub mod account;
mod ckpt;
#[doc(hidden)]
pub mod clock;
pub mod cluster;
pub mod conn;
pub mod control;
mod crc32c;
mod followup;
mod id;
mod index;
pub mod lease;
mod links;
mod node;
mod node_link;
pub mod pacer;
mod part;
pub mod placement;
mod promote;
mod readiness;
mod replica;
pub mod ring;
mod seed;
mod sender;
mod session;
mod shard;
pub mod slot;
mod space;
mod sys;
mod table;
pub mod tls;
#[doc(hidden)]
pub mod trace;
mod types;
pub mod wal;
pub mod witness;
#[doc(hidden)]
pub mod xnode;
mod xxh3;

#[cfg(test)]
#[path = "../tests/hostile/each.rs"]
mod each;
#[cfg(test)]
#[path = "../tests/common/rng.rs"]
mod rng;
#[doc(hidden)]
pub mod testdir;

pub use ckpt::{Checkpointer, Done, Place, Progress};
#[doc(hidden)]
pub use ckpt::{HELD, Manifest, Part};
pub use followup::{Intake, IntakeGauges, Item, Parcel};
pub use id::{IdMap, ObjectId, SLOTS};
pub use index::MAX_KEY;
pub use links::From as LinksFrom;
#[doc(hidden)]
pub use node::read_authority;
#[doc(hidden)]
pub use node::{hold, open_history, put, read_history};
pub use node_link::{Config as LinkConfig, LinkGauges};
pub use part::{CkptConfig, PartGauges, SyncTokens};
pub use promote::{Order, Team, adopt_map};
#[doc(hidden)]
pub use readiness::{Ask, Did, Heard, Held, Seen, Talk, Why};
pub use replica::LinkStats;
pub use sender::{Greeting, Replica, Shipped};
#[doc(hidden)]
pub use sender::{PAUSED, READS, STALLED};
#[doc(hidden)]
pub use session::request_hash;
pub use session::{Seq, now_s};
#[doc(hidden)]
pub use shard::high_water;
pub use shard::{
    Admission, Adopt, Chain, Config, DEFAULT_SEGMENT_BYTES, Decided, Durability, ExecOptions, Halt, Image, Limits,
    Object, OpenError, Pending, Probe, Rebind, Reply, Report, Shard, Stats, Step, init, init_with, lock, owner,
    read_superblock, recover, replay,
};
#[cfg(feature = "faults")]
#[doc(hidden)]
pub use space::PLACEMENT_HOOK;
#[doc(hidden)]
pub use space::{Placement, Superblock, check_placement, random_uuid};
#[doc(hidden)]
pub use sys::{allowed_cpus, block_stop_signals, boot_ns, pin_to_cpu, random_u64, set_backlog, wait_signal};
#[doc(hidden)]
pub use types::FollowUp;
pub use types::Status;
pub use types::{is_index, is_mutation, is_read};
#[doc(hidden)]
pub use xxh3::hash;
