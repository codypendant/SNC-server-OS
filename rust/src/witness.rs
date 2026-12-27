//! The Rust witness (`snc_rs_witness`): the C++ witness's protocol, state file and exit statuses.

pub mod ha;
pub mod net;
pub mod paxos;
pub mod serve;
mod trace;

use std::io::Write;

use crate::sys::random_u64;

/// One line of the witness text protocol: fields between ASCII whitespace, then possibly a body that is
/// the rest of the line. Bodies are opaque bytes.
pub struct Line<'a>(pub &'a [u8]);

impl<'a> Line<'a> {
    pub fn word(&mut self) -> Option<&'a [u8]> {
        let space = |b: &u8| b.is_ascii_whitespace() || *b == 0x0b;
        let s = &self.0[self.0.iter().position(|b| !space(b))?..];
        let (word, rest) = s.split_at(s.iter().position(space).unwrap_or(s.len()));
        self.0 = rest;
        Some(word)
    }

    /// The next field as a plain decimal number of at most 20 digits.
    pub fn number(&mut self) -> Option<u64> {
        let w = self.word()?;
        if w.len() > 20 || !w.iter().all(u8::is_ascii_digit) {
            return None;
        }
        str::from_utf8(w).ok()?.parse().ok()
    }

    pub fn body(self) -> &'a [u8] {
        &self.0[self.0.iter().take_while(|b| **b == b' ').count()..]
    }
}

/// One line to standard output. Unlike println!, a closed one is no reason to stop.
pub fn say(line: std::fmt::Arguments) {
    let _ = std::io::stdout().write_all(format!("{line}\n").as_bytes());
}

/// The same to standard error, for a reason to stop: the exit status must not depend on who reads it.
pub fn complain(line: std::fmt::Arguments) {
    let _ = std::io::stderr().write_all(format!("{line}\n").as_bytes());
}
