//! `SNC_TRACE=1`: "T <CLOCK_MONOTONIC ns> <pid> EVENT k=v ..." lines on standard error (docs/TRACING.md).

use std::cell::RefCell;
use std::io::Write;
use std::sync::LazyLock;

use crate::sys::monotonic_ns;

static ON: LazyLock<bool> = LazyLock::new(|| std::env::var("SNC_TRACE").is_ok_and(|v| v.starts_with('1')));

pub fn on() -> bool {
    *ON
}

pub fn emit(event: std::fmt::Arguments) {
    if on() {
        let line = format!("T {} {} {event}\n", monotonic_ns(), std::process::id());
        let _ = std::io::stderr().write_all(line.as_bytes());
    }
}

thread_local! {
    static CALLER: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Who asks, outermost first: "watch/propose/read_latest". It only labels the lines of `asked`.
pub struct Caller(usize);

impl Caller {
    pub fn enter(name: &str) -> Caller {
        CALLER.with_borrow_mut(|c| {
            let outer = c.len();
            if on() {
                *c += if outer == 0 { "" } else { "/" };
                *c += name;
            }
            Caller(outer)
        })
    }

    pub fn path() -> String {
        CALLER.with_borrow(String::clone)
    }
}

impl Drop for Caller {
    fn drop(&mut self) {
        CALLER.with_borrow_mut(|c| c.truncate(self.0));
    }
}

/// A request's first word, and its second when that is short: a sub-verb or a machine, never a payload.
pub fn verb(line: &[u8]) -> String {
    let mut words = line.splitn(3, |b| *b == b' ');
    let first = words.next().unwrap_or_default().len();
    let second = words.next().map(|w| w.len()).filter(|n| *n <= 12).map_or(0, |n| 1 + n);
    String::from_utf8_lossy(&line[..(first + second).min(40)]).replace(['\r', '\n'], " ")
}

pub fn asked(line: &[u8], port: u16, conn: &str, ok: bool) {
    if on() {
        let caller = Caller::path().replace(' ', "_");
        let caller = if caller.is_empty() { "-" } else { &caller };
        let (verb, ok) = (verb(line), u8::from(ok));
        emit(format_args!("ha_ask caller={caller} verb={verb} port={port} conn={conn} ok={ok}"));
    }
}

#[cfg(test)]
mod tests {
    use super::verb;

    #[test]
    fn a_verb_is_cut_as_in_cxx() {
        let long = "A".repeat(41);
        for (line, expect) in [
            ("", ""),
            ("READ ha/0", "READ ha/0"),
            ("READ 123456789012 x", "READ 123456789012"),
            ("READ 1234567890123 x", "READ"),
            ("A  b", "A "),
            ("A\rB", "A B"),
            (&long, &long[..40]),
            (&format!("{} b", &long[..39]), &format!("{} ", &long[..39])),
        ] {
            assert_eq!(verb(line.as_bytes()), expect, "{line}");
        }
    }
}
