//! Rust-native SNC engine core, slice 1: one shard that owns objects by 128-bit ObjectID,
//! `execute`, a WAL whose acknowledgements follow durability, and crash recovery.
//! The spec (docs/spec) is authoritative; the C++ engine is the behavioral reference.
#![deny(unsafe_code)]

pub mod account;
mod crc32c;
mod id;
pub mod lease;
mod node;
pub mod ring;
mod shard;
mod space;
mod sys;
mod types;
pub mod wal;
pub mod witness;

#[doc(hidden)]
pub mod testdir;

pub use id::ObjectId;
pub use shard::{
    Config, DEFAULT_SEGMENT_BYTES, Durability, ExecOptions, Object, OpenError, Pending, Reply, Shard, init, init_with,
    recover, replay,
};
#[cfg(feature = "faults")]
#[doc(hidden)]
pub use space::PLACEMENT_HOOK;
#[doc(hidden)]
pub use space::{Placement, check_placement};
#[doc(hidden)]
pub use sys::{block_stop_signals, wait_stop_signal};
pub use types::Status;
