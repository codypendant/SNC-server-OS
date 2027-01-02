//! Mint leases (docs/AFR_LEASE_BLOCKS_FIRST_START.md): every ID comes from a block that one named authority gave to this
//! directory and to no one else. There is no local counter.

use std::io;
use std::net::SocketAddr;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::shard::OpenError;
use crate::space::Superblock;
use crate::trace::Caller;
use crate::witness::net;

/// Below this, leases came from the counter older builds kept in the superblock.
pub const FIRST_BLOCK_LEASE: u64 = 1 << 32;
const LEASE_END: u64 = 1 << 56;
const BLOCK_LEASES: u64 = 1 << 16;

/// Leases `[lo, hi)` and the identity of the authority that gave them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub lo: u64,
    pub hi: u64,
    pub authority: u64,
}

type Take = dyn Fn(u64) -> Option<Block> + Send + Sync;

/// The authority a node names, and how to ask it for at least that many leases.
pub struct Leases {
    authority: u64,
    take: Box<Take>,
}

impl Leases {
    pub fn new(authority: u64, take: impl Fn(u64) -> Option<Block> + Send + Sync + 'static) -> Leases {
        Leases { authority, take: Box::new(take) }
    }

    /// The members of a witness group. Loopback only: this build does not authenticate them.
    pub fn from_witnesses(authority: u64, members: Vec<SocketAddr>) -> Leases {
        Leases::new(authority, move |want| ask_members(&members, want))
    }

    pub(crate) fn authority(&self) -> u64 {
        self.authority
    }

    pub(crate) fn ask(&self, want: u64) -> Option<Block> {
        (self.take)(want)
    }

    /// A fresh block for the directory `sb` describes, refused unless it is the named authority's, the recorded one's,
    /// and above everything the directory used.
    pub(crate) fn take(&self, want: u64, sb: &Superblock) -> Result<Block, OpenError> {
        let refuse = |m: &str| Err(OpenError::Lease(m.into()));
        if self.authority == 0 {
            return refuse(
                "no named lease authority: an SNC node mints only from lease blocks of the lease authority it names \
                 (--lease-authority)",
            );
        }
        let Some(b) = self.ask(want) else {
            return refuse("no mint lease block from the lease authority");
        };
        if b.lo < FIRST_BLOCK_LEASE || b.hi > LEASE_END || b.hi < b.lo || b.hi - b.lo < want {
            return refuse("no mint lease block from the lease authority");
        }
        if b.authority == 0 {
            return refuse("the lease authority has no identity");
        }
        if b.authority != self.authority {
            return refuse("the lease authority is not the one this cluster names");
        }
        if sb.lease_authority != 0 && b.authority != sb.lease_authority {
            return refuse("the lease authority is not the one this directory took blocks from");
        }
        if b.lo < sb.lease_hi.max(sb.next_lease) {
            return refuse("the lease authority gave a block below one this directory used");
        }
        Ok(b)
    }
}

fn ask_members(members: &[SocketAddr], want: u64) -> Option<Block> {
    let _caller = Caller::enter("lease_blocks");
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        for m in members {
            let reply = ask(m, &format!("LEASES TAKE {}\n", want.max(BLOCK_LEASES)), Duration::from_secs(4));
            if let Some(b) = reply.ok().and_then(|r| parse_block(&r)).filter(|b| b.hi.saturating_sub(b.lo) >= want) {
                return Some(b);
            }
        }
        sleep(Duration::from_millis(100));
        if Instant::now() >= end {
            return None;
        }
    }
}

fn parse_block(line: &str) -> Option<Block> {
    let mut w = line.split_ascii_whitespace();
    if w.next()? != "BLOCK" {
        return None;
    }
    Some(Block {
        lo: w.next()?.parse().ok()?,
        hi: w.next()?.parse().ok()?,
        authority: u64::from_str_radix(w.next()?, 16).ok()?,
    })
}

/// One request on its own connection: a line out, a line back, all within `timeout`.
#[doc(hidden)]
pub fn ask(to: &SocketAddr, line: &str, timeout: Duration) -> io::Result<String> {
    let SocketAddr::V4(to) = to else { return Err(io::ErrorKind::PermissionDenied.into()) };
    let reply = net::ask(*to, line.trim_end().as_bytes(), timeout)?;
    String::from_utf8(reply).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::each::{each, near, scar};

    const ID: u64 = 0xabc;
    const LO: u64 = FIRST_BLOCK_LEASE + 100;

    fn sb(next_lease: u64, lease_hi: u64, lease_authority: u64) -> Superblock {
        Superblock { next_lease, lease_hi, lease_authority, ..Superblock::new([1; 16]) }
    }

    fn take(named: u64, b: Option<Block>, sb: &Superblock) -> Result<Block, String> {
        Leases::new(named, move |_| b).take(4, sb).map_err(|e| format!("{e:?}"))
    }

    /// Of a witness that says anything: no block that the directory did not ask for, or may not use, is taken.
    #[test]
    fn no_other_block_is_taken_whatever_is_said() {
        let real = format!("BLOCK {LO} {} {ID:016x}", LO + 4);
        each(
            |_| (),
            |(), _, rng| {
                let mut b = real.clone().into_bytes();
                if rng.chance(50) {
                    let n = near([LO, LO + 4, ID, FIRST_BLOCK_LEASE][rng.below(4) as usize], rng);
                    let words: Vec<_> = real.split(' ').collect();
                    let at = 1 + rng.below(3) as usize;
                    let word = if at == 3 { format!("{n:x}") } else { n.to_string() };
                    b = [&words[..at], &[&word], &words[at + 1..]].concat().join(" ").into_bytes();
                }
                if rng.chance(50) {
                    let end = b.len();
                    scar(&mut b, (0, end), rng);
                }
                let Ok(said) = String::from_utf8(b) else { return };
                let (used, block) = (if rng.chance(50) { 1 } else { LO - 2 + rng.below(5) }, parse_block(&said));
                let w: Vec<_> = said.split_ascii_whitespace().collect();
                let n = |at: usize, base| {
                    let v = w[at].strip_prefix('+').unwrap_or(w[at]);
                    u64::from_str_radix(v, base).ok().filter(|_| !v.starts_with('+'))
                };
                let want = (w.len() > 3 && w[0] == "BLOCK").then(|| Some((n(1, 10)?, n(2, 10)?, n(3, 16)?))).flatten();
                assert_eq!(block.map(|b| (b.lo, b.hi, b.authority)), want, "{said}");
                let fits = want.is_some_and(|(lo, hi, id)| {
                    id == ID && lo >= used && lo >= FIRST_BLOCK_LEASE && hi <= LEASE_END && hi >= lo && hi - lo >= 4
                });
                assert_eq!(take(ID, block, &sb(1, used, ID)).is_ok(), fits, "{said}, {used} used");
            },
        );
    }

    #[test]
    fn a_block_is_taken_only_from_the_named_authority_and_above_what_was_used() {
        let b = Block { lo: LO, hi: LO + 4, authority: ID };
        let fresh = sb(1, 0, 0);
        let refused = |r: Result<Block, String>, why: &str| assert!(r.as_ref().unwrap_err().contains(why), "{r:?}");
        assert_eq!(take(ID, Some(b), &fresh), Ok(b));
        assert_eq!(take(ID, Some(b), &sb(LO, LO, ID)), Ok(b));
        refused(take(0, Some(b), &fresh), "no named");
        refused(take(ID, None, &fresh), "no mint lease block");
        refused(take(ID, Some(Block { lo: FIRST_BLOCK_LEASE - 1, ..b }), &fresh), "no mint lease block");
        refused(take(ID, Some(Block { hi: LO + 3, ..b }), &fresh), "no mint lease block");
        refused(take(ID, Some(Block { hi: LO - 1, ..b }), &fresh), "no mint lease block");
        refused(take(ID, Some(Block { hi: LEASE_END + 1, ..b }), &fresh), "no mint lease block");
        refused(take(ID + 1, Some(b), &fresh), "this cluster names");
        refused(take(ID, Some(b), &sb(LO, LO, ID + 1)), "took blocks from");
        refused(take(ID, Some(b), &sb(1, LO + 1, ID)), "below one");
        refused(take(ID, Some(b), &sb(LO + 1, 0, ID)), "below one");
    }

    #[test]
    fn a_block_line_is_read_whole_or_not_at_all() {
        assert_eq!(parse_block("BLOCK 5 9 00ff\n"), Some(Block { lo: 5, hi: 9, authority: 255 }));
        for bad in ["NO no quorum", "BLOCK 5 9", "BLOCK 5 x 1", "BLOCK -5 9 1", ""] {
            assert_eq!(parse_block(bad), None, "{bad}");
        }
    }
}
