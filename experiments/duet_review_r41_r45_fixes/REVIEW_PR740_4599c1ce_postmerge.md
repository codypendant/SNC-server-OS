# Duet post-merge review: PR #740 "Rust witness 1: state file, ballots and placement"

- PR head reviewed: 4599c1ce (merge commit 8edd4b32 on main)
- Tested on: current main 08de7845 (includes #755 and #756), worktree /tmp/duet740/wt
- Scope: #740's own code (rust/src/witness/{paxos,serve,net}.rs, rust/src/witness.rs, rust/src/bin/snc_rs_witness.rs,
  rust/src/sys.rs getifaddrs, rust/tests/witness.rs, witness_build.sh, own_net.sh, workflow), compared to
  tools/paxos.h and tools/snc_witness.cpp.
- Builds: C++ CMake Release (snc_server snc_witness snc_ctl test_cluster test_migrate), Rust `cargo build --release`, -j3.

## Verdict

No safety finding. Three LOW parity findings (Rust differs from C++ only on input C++ never writes or sends),
one LOW test gap. Nothing here blocks the Rust transition.

## What ran (RUN)

| What | Count | Result |
|---|---|---|
| `cargo test --release --test witness -- --ignored` (5 tests: acceptor schedule, proposers, mixed groups under kills x2, lease blocks) | seeds 1, 2, 3, 7, 4242 = 25 test runs | 25/25 pass (~70 s each seed) |
| `tests/test_paxos_ballots.py` with 1, 2, 3 Rust witnesses (build-one / build-two / build-rs) | 3 | 3 pass |
| `tests/test_witness_hardening.py` same three builds | 3 | 3 pass |
| `build-one/test_cluster`, `build-two/test_cluster` | 2 | 2 pass |
| `build-two/test_migrate` (wrapper logged 81 starts each of ids 0,1,2; ids 0 and 2 were Rust) | 1 | pass, 67 scenarios |
| State-file differential probe (probes/statefile_probe.py): same bytes to a lone C++ and a lone Rust witness; start/refuse + exit code, READs, a PREPARE, final file compared | 78 files | 77 same, 1 differs (F1) |
| Ballot/request differential probe (probes/ballot_probe.py), debug on and off | 128 requests | 114 same, 14 differ (F2; all malformed input) |
| COMMIT at u64::MAX version (probes/commit_max.py) | 1 | file differs (F3) |
| Mutants | 5 | see below |

Notes: own_net.sh needs `ip`, which this machine lacks, so all suites ran directly in the host namespace,
serially. Logs in /tmp/duet740/out/*.log and probes/*.out.

State-file attacks covered (all RUN, both binaries, same outcome unless noted): empty, blank lines, legacy
(unnamed) file, 4096 zero bytes, zeros appended to a good file, truncated mid-number, truncated after a key,
truncated in a body, truncated at a line boundary (promised/accepted lines missing), no final newline,
older copy, mixed named/unnamed, 1- and 4-field open/promised, -1, +5, 0x10, 5abc, u64 max, u64 max+1,
20- and 21-digit zero-padded numbers, missing version/value, bad ballot, unknown key, CRLF, tab/VT/FF
separators, NUL in machine and body, high bytes, duplicate lines, NBSP separator, a directory instead of a
file, 26 single-bit flips across the file, and internally inconsistent files (open below chosen, accepted
version not the open one, accepted ballot above promised, open 0). "Wrong uuid" does not apply: the Paxos
state file holds no uuid.

Ballot attacks (RUN): duplicate PREPARE ballot (NACK in both), older ballot, ACCEPT at the promised ballot,
same ballot with another value, old-ballot ACCEPT after a newer promise, a proposer at ballot u64::MAX
(both then NACK every later PREPARE: see shared note S2), over-u64 ballot, version u64::MAX. Concurrent
proposers: covered by the two mixed-group under-kills tests (4 clients, kills, lost COMMITs), 5 seeds.

## Findings

F1 LOW (parity, RUN). State file line `promised ha/0 000000000000000000005` (a 21-character all-digit
number): C++ refuses to start (exit 2, "cannot read line"; paxos.h load() caps a number at 20 characters),
Rust starts with promised 5. Neither binary ever writes such a line, so no real file reaches this. Fix if
exact parity is wanted: cap the field length in `Line::number` for the file loader.

F2 LOW (parity, RUN; C++ is the looser one). On the wire C++ reads numbers with `istream >> u64`, Rust
with a strict decimal parse. Differing replies (both debug settings):
- `PREPARE m 1 -1 0 -` C++ `NACK 18446744073709551615`, Rust `NO bad request`; `ACCEPT m 1 -1 1 neg`
  after a promise at u64::MAX: C++ `ACCEPTED` (-1 read as u64::MAX), Rust `NO bad request`.
- `PREPARE m 1 +7 0 -` C++ reads 7, Rust refuses.
- `ACCEPT p 0 1 0 -` C++ `LATE 0 -`, Rust `NO bad request` (version 0).
- `PLACEMENT CAS -1 x` and `PLACEMENT CAS 5abc x`: C++ `NO version 0`, Rust `NO bad request`.
- `DEBUG SKIP-COMMIT` (no number), `DEBUG SET-COUNTER -1`: C++ `OK`, Rust `NO bad request`.
The earlier #740 reviewer comment already listed `+8` and ballot 0 as going to PR 756; on current main
(after 756) these still differ. No peer of either binary sends these forms (INFERRED from the senders in
paxos.h / paxos.rs, which only format u64 with to_string). Rust's refusals are the safer side.

F3 LOW (parity, RUN). `COMMIT q 18446744073709551615 z` on a fresh witness: C++ writes `open q 1`
(version+1 wraps to 0, open_instance no-op), Rust writes `open q 18446744073709551615` (saturating_add).
Replies are identical (`LATE ...` afterwards in both); only the file line differs. No effect on safety
(INFERRED: no instance above u64::MAX can be opened in either).

F4 LOW (test gap, RUN). Mutant M5 (Rust loader stops refusing extra fields on `open`/`promised` lines)
survives the Rust witness tests' file comparison and test_witness_hardening (h9 covers "unknown line",
"unreadable", "glued", "negative", "mixed", but not an extra field). My probe catches it
(probes/statefile_probe_M5.out: `open ha/0 4 5` starts under M5, C++ refuses). Suggest adding that file
to h9's refusal list.

## Mutants (RUN; each restored with git checkout, worktree clean after)

| # | Change | Caught by |
|---|---|---|
| M1 | acceptor promises at a PREPARE ballot equal to `promised` | acceptors_answer_one_random_schedule_alike (fails at once) |
| M2 | phase 1 keeps the first accepted value, not the highest-ballot one | proposers_decide_alike (fails at once) |
| M3 | drop the "both unnamed and named" check | survives; INFERRED equivalent: in unnamed mode every 3-field open/promised line already fails to parse, so the file is still refused (only the message differs) |
| M4 | unknown keys accepted silently | test_witness_hardening h9 |
| M5 | extra fields on open/promised accepted | survives the suites; caught by my probe (F4) |

## Shared with C++ (not #740 defects; RUN, same in both)

S1. A torn or truncated file that still parses is accepted by both: missing promised/accepted lines,
`promised ha/0 1234` cut to `promised ha/0 12`, a body cut short, an older copy. Saves are tmp+fsync+rename+dir
fsync in both, so a torn file should only come from outside damage (INFERRED from the save code).
S2. Once an acceptor has promised ballot u64::MAX, no PREPARE can win on that machine again, in either
binary. In C++ a request carrying ballot `-1` gets there; Rust refuses that form (F2).
S3. Inconsistent files (accepted version not the open instance) load in both and answer `PROMISE 9 7 y` for
instance 4; a proposer adopting it is refused by ACCEPT's version check (INFERRED from both handlers).

## Code read (READ, not run)

Compared line by line: Acceptor open/learn, PREPARE/ACCEPT/COMMIT/READ handlers, LATE/NO behind/NACK order,
read_latest, read_linear, propose (fresh/adopted), next_ballot and saw_ballot, save order and failure steps,
create_state (link, never replace), decode, placement GET/SYNC/INIT/CAS, DEBUG verbs and their gate,
the command-line checks. Rust is equal or stricter everywhere I looked. Small differences seen: Rust saves
a learned base also on a `NO behind` reply (C++ keeps it in memory until the next save; the test models
this), Rust never creates an empty machine entry on a stray COMMIT/PREPARE (C++ does; the test filters
empty entries), Rust counts an unparseable PROMISE as no promise (C++ counts it).

## Codex

No Codex comment or review on #740 (issue comments, reviews and review comments read via gh api). Two
comments from the codypendant account: a fresh reviewer's APPROVE at 4599c1ce (idle-connection flood
finding routed to #756) and the behaviour-list rows.

## Not run

- own_net.sh / network namespaces (no `ip` here); suites ran in the host namespace.
- Lease suites (test_lease_blocks, test_lease_witness, test_refound_state): #755 scope.
- TLS (not built in Rust), real power loss, fsync under fault injection beyond the hardening tests,
  sanitizers/Miri on sys.rs getifaddrs, 5-witness groups, the idle-connection flood (already reported).
- No push, no GitHub comment, no PR change.
