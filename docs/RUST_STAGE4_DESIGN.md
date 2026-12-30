# Rust Stage 4: design

**Status: PROPOSED**, revision 2 (answers Codex 8214766434 and Duet `7d01e51d`). cody accepted the Stage 3 result on
2026-12-30 and asked for this design ("Accept all, start Stage 4 design"). It contains no engine code and gives no go
for any. The TLS library is its own question (RB-6, section 6).

**In short.** Stage 4 makes two Rust nodes a pair: one serves, the other holds a full copy and takes over. The bytes on
the wire and on disk stay those of C++, so every half is built against a C++ other half before two Rust halves meet. One
C++ weakness should not be copied: a standby takes any amount of data into memory (AFR-R-15). I propose ten slices.

Labels: RUN = I ran it (C++ of `021408c7`; `experiments/rust_stage4_entry/`). READ = read in that source. EXT = an
outside source, listed in section 9. INF = follows from those.

## 1. What Stage 4 builds

790 rows of the behavior list belong to it: 205 yes, 52 partial, 533 no. The witness is built (202 of the yes rows are
`snc_witness` and Paxos). What is left:

| Part | Contract |
|---|---|
| Copying: the stream between two nodes, catch-up from disk, seeding a new standby, asynchronous pairs, reads on the standby | [REPLICATION](REPLICATION.md) |
| Who serves: the primary lease, term adoption, promotion, a replaced primary that withdraws | [primary lease](AFR_PRIMARY_LEASE_DESIGN.md), [standby term](AFR_STANDBY_TERM.md) |
| When a write is OK: two copies, READY and NOT READY | [two copies](AFR_TWO_COPY_DEFAULT.md), [readiness](SYNC_READINESS.md) |
| Starts: the check against the standby, `ha-hold`, `--rejoin`, `--resume-single-copy`, the emptied primary, exits 5 to 12 | [restart yield](AFR_RESTART_YIELD_DESIGN.md), [empty primary](AFR_EMPTY_PRIMARY.md) |
| TLS on every port, of the server and of the witness | [port authentication](PORT_AUTHENTICATION_DESIGN.md) |

After it a Rust pair does what a C++ pair does (F2). Not in it: clusters, slot moves and links between groups (Stage 5),
Rust as the default engine (RB-7), a third node, any R640 run.

## 2. How Rust does it, where it differs from C++ inside

Everything a client, an operator, a witness or the other node can see stays as in C++.

- **One place says "durable".** Every answer that waits already asks one function, `Shard::durable_lsn()`. In a
  synchronous pair it becomes the smaller of "on this disk" and "acknowledged by the standby". What the local disk alone
  decides (the standby's own acknowledgement, a checkpoint's wait, what may be reclaimed) asks the log writer and is
  named so. C++ has the same rule in `Shard::durable`.
- **One place asks "may I serve".** A client's request enters a shard at one point. The lease is checked there, before
  the session, the follow-up gate and the lookup. C++ checked it later in two paths and applied requests twice
  (AFR-R-61, corrected). Answers to another shard and follow-ups have their own check, as in C++.
- **A shard never dials.** C++ resolves names and connects on the shard's thread. In Rust one dialing thread per process
  resolves, connects with a time limit, later does the TLS handshake, and hands the shard a ready connection. That needs
  no new unsafe code, and it is the thread TLS needs anyway.
- **What the server tells the witnesses is a function without input or output.** C++ keeps about ten variables in the
  main loop of `snc_server.cpp`. In Rust: state and what was seen in, the next request out. So a test can try every
  order of lost answers, restarts and lost standbys, instead of the orders that a process test happens to hit.
- **One lock for term, promotion and checkpoint,** held by the control side and never by a shard. In C++ adopting a term
  on a shard's thread was a deadlock (`engine.cpp`, `adopt_term`).
- **Reused as they are:** the reading of a log for catch-up (recovery's scan), the first pass over all accounts after a
  start (also after a promotion), the copy of a checkpoint (backup's files), the lease client, the witness's record
  type.

## 3. The question: how much may a standby take into memory? (AFR-R-15)

RUN, `standby_memory.py`: one connection says hello as a primary and announces a frame of 4 GiB. The C++ standby grows
from 11 MiB to 1,968 MiB while 1 GiB arrives, and nothing stops it. READ: the same loop also runs for an honest primary.
`Receiver::poll` reads until the socket is empty before it applies anything, and `append_raw` has no budget, so in
catch-up or in an asynchronous pair a standby with a slow disk keeps the difference in memory until it is killed. It has
not been driven there with an honest primary (not run). In a synchronous pair the primary's own budgets bound it (INF).

**Proposed rule, S4-2.** No byte on the wire changes.

1. A standby applies the stream one atomic group at a time, not one frame at a time. It needs room for one group.
2. A record that claims more than the format allows (1 MiB of payload), or a group of more than 4 records, ends the
   link, as a damaged record does today. The largest group the engine writes has 3 (object, second object, session).
   Whoever later writes a larger group must first raise this limit in both engines, or a mixed pair breaks the link on
   an honest stream.
3. While the standby's own log has its budget or more waiting for the disk (`--wal-buffer-budget-bytes`, as for a
   primary), it stops reading. TCP then slows the primary. With less waiting, it takes the next group whole, so a budget
   smaller than a group still makes progress.

**The most it can hold,** per shard: the budget, one whole group above it (at most 4 records), and one receive buffer
that has room for the largest group. That is the budget plus about 8 MiB, whatever the primary sends.

**Two positions stay apart.** What the standby's own disk holds decides its acknowledgement, its checkpoints and what it
may delete. What both copies hold decides the primary's OK. Neither stands in for the other (section 2, first point).

Why not a limit on the frame: a frame is a whole flush, and a flush has no largest size in the protocol. A limit would
refuse an honest primary for ever.

| Attack on the rule | Result |
|---|---|
| The link breaks in the middle of a frame | The standby holds whole groups and asks for the next record. The primary already resumes inside a frame (READ, `position_at`) |
| Promotion in the middle of a frame | Nothing half applied: an incomplete group is never applied |
| The primary's lease questions wait behind the data that is not read | **Real.** If the standby needs more than 0.9 s for its budget, the lease runs out and the primary answers `E_STALE` to reads. Today the standby would take the data in and answer. It is safe, not wrong, and a first catch-up is not affected: NOT READY is on record then, and the primary may serve reads. To be tested with a disk slowed to 50 ms a write |
| A standby that reads slowly is taken for a silent one | The primary counts acknowledgements, and those go on |

**Tests of the rule,** on both engines: `standby_memory.py` stays below the limit above; a budget smaller than one
group; a disk that stands still for longer than the lease, then goes on, after which the pair serves and becomes READY
again; the link cut and made again inside a frame.

I recommend the rule for both engines, as the plan says for a gap that a stage settles: the Rust one in slice A1, the
C++ one as a pull request of its own with the shared test, both reviews and cody's merge tap.

## 4. Gaps that stay as they are

Each is a stated limit in both engines, and a test pins it.

| Gap | Why it stays |
|---|---|
| **Pairs without witnesses** (AFR-R-10 to 13, and the emptied primary without witnesses, ED-5): a replaced primary can forget that it was replaced, and `PROMOTE` has no check. If the primary may go on alone (asynchronous, or a synchronous timeout above 0), an acknowledged write can be lost | Nothing on two nodes can tell a dead partner from a cut cable. READ, `snc_server.cpp` 927: a pair that may go on alone starts only with `--accept-acked-write-loss`; a synchronous pair with `--replica-timeout-ms 0` starts without it, because it never goes on alone. Rust keeps both, and D3 tests the accepted and the refused starts. **S4-3** asks cody to confirm it |
| An old copy put back by hand without the restore procedure (AFR-R-55) | Decided: BR-4, deferred |
| A witness restored from an old state file (AFR-R-19); a placement read costs a write round (AFR-R-31) | Decided: RB-5, today's protocol |
| Restarts where both copies are equal resume the old term; two faults at once | Stated in [REPLICATION](REPLICATION.md), "Not covered" |

## 5. Slices and their tests

"Half against half" means that the new Rust half runs against the C++ other half first.

| Slice | Builds | Shown by |
|---|---|---|
| **A1. Standby** | `--standby`: hello and its refusals, records into log, memory and index, acknowledgements, role and history files, no client answers (`E_STANDBY`); S4-2 | a C++ primary with a Rust standby: same logs record for record; the standby killed at every write; every refusal of the hello; the stray connections of `test_afr_r42`; the memory test of section 3 |
| **A2. Primary** | `--replica-of`, synchronous and `--async-replica`: send at the start of a flush, two-copy rule of `durable_lsn`, catch-up from memory and disk, rate limit, timeouts, log kept for the standby | a Rust primary with a C++ standby, then two Rust nodes; the cases of `test_replication` (late, outage, hung, diverged, silent hello); a hung or slow standby; every write whose OK stands for two copies is in the standby's log at the moment of the OK. Writes that need only this copy (asynchronous, or a primary allowed to go on alone) are tested apart, also with the standby away: OK from the local disk, and no claim about the other copy |
| **B. Seeding** | `--seed-port`, `--seed-from`; checkpoints and log pinned while sent; the checkpoint at the first start of a seeded standby (Stage 2, S2-3) | each engine seeded by the other; a kill at every step; the primary's checkpoint and a seed at once; a seed cut short is fetched again |
| **C. Promotion** | `PROMOTE` and SIGUSR1, term adoption, the listener that refuses the old term, withdrawal, transfers resumed, sessions kept; `--standby-reads` | failover under transfers and sequenced requests: every balance exact, every resend answered; promotion against a running checkpoint and against adoption; the 200 kills of Stage 3's transfers with a failover instead of a restart |
| **D1. Lease and readiness** | the primary lease; `--witness`: NOT READY, READY, `SLOT`, the first record; `achievable` and the other STATUS fields | `test_primary_lease`, `test_sync_readiness`, `test_two_copy`, `test_ready_order`, `test_resend_refusals`; the witness talk tried in every order (below) |
| **D2. Promotion proof** | `proven` frames, the guarded `PROMOTE`, `FORCE`, the endpoint check | `test_proven`, `test_promote_guard`, `test_standby_term_pair` |
| **D3. Starts** | the check against the standby, `ha-hold`, `--rejoin`, `--resume-single-copy`, exits 5 to 12, `--adopt-role`, and which pairs without witnesses may start | `test_restart_yield`, `test_empty_primary` without clusters, `test_backup_restore`; every exit from both engines in the same state |
| **E1 to E3. TLS** | E1 the library, stream, seed and witness ports; E2 the admin port; E3 the client port | the three `test_port_auth` suites, with C++ and Rust on either end of each port. **Not before RB-6** |

**Order.** A1, A2, then B and C side by side, then D1, D2, D3. E1 can start beside A2 once RB-6 is answered. That is ten
slices; with the witness it is close to the 14 of the plan.

**Witness talk in every order (D1, D2).** The function of section 2 runs together with a small model of the rest:

- the witnesses' record: version, READY or NOT READY, term, which node is primary;
- per shard of the standby: what its disk holds, and whether it holds a proof (`proven`), for which term. A restart of
  the process loses the proof and may lose the last flush. A lost link loses neither;
- the primary: its term, and the NOT READY that its next READY names (`after=N`).

Every order of: request lost, answer lost, late duplicate, link lost, standby restarted with and without its last flush,
standby reseeded, primary restarted, promotion asked for.

| Checked | Rule |
|---|---|
| When READY is sent | each shard of the standby holds everything acknowledged up to then, shown at this term, after the NOT READY that `after=N` names |
| While READY is on record | **no claim that the standby holds everything now.** It may have restarted since and lack its last flush |
| When a node is promoted | the record is READY, every shard holds a proof of the current term from this process, and nothing acknowledged is missing. A proof from before a restart or of an older term promotes nothing |
| Always | no two nodes may serve |
| Later READY again | only from states with a witness majority that can be reached, both nodes able to run and records moving. Left out: states that wait for an operator (`ha-hold`, a rejoin or a reseed) |

One trace is written out as a test of its own, in the model and with processes: READY is on record, the standby restarts
without its last flush, and promotion is asked for before it has caught up. It must be refused until the link has proven
the standby again.

Broken builds that must fail: `after=` left out, READY on the old proof, a proof kept across a restart, a proof of an
older term accepted, one shard's proof taken for all, the lease check left out.

**Mixed pairs.** The process tests start both nodes from one build directory. A small wrapper picks the engine per data
directory, in four ways: C++/Rust, Rust/C++, Rust/Rust, and a node that changes engine at every restart. The last one is
the rolling change from C++ to Rust and back. `rust-witness.yml` already does this for witnesses.

**Shared by all,** as in Stage 3: the behavior list, broken builds that each slice's tests must catch, the cases Duet
names run at volume, no skipped test.

**Merge rule, proposed.** As in Stage 3, green on both engines, and **every slice needs Codex and Duet at the exact
head**: A1, A2, C and D1 to D3 decide who serves and when a write is OK; B publishes a seed and the state a standby
restarts from; E1 to E3 change what a port accepts. The C++ part of S4-2 needs both reviews and cody's tap.

**The stage's result** comes after the TLS slices. If RB-6 is still open when D3 is merged, a result for A1 to D3 names
TLS as deferred, and the stage is not called finished.

**Time (INF).** Stage 3 took about 11 hours from the go to the last merged code. This stage has twice the slices and the
hardest tests, so two to four days at the same review pace, TLS included if RB-6 is answered early.

## 6. RB-6: which TLS library?

This is a question of its own. A yes to the design is not a yes to this, and no TLS code or dependency comes before it.

**What is decided.** cody said yes to PA-2 on 2026-12-15 in its first form: OpenSSL for C++, "and rustls for the Rust
lane when it gets networking". The Rust plan then deferred the choice until a short measured comparison (RB-6, Codex's
advice). Today the Rust engine has no outside library at all.

**What it must do (READ, `tls.cpp`).** TLS 1.3 only, both sides with certificates, no tickets, no resumption, no early
data; one protocol name per port; read the name `snc://CLUSTER/ROLE/NAME` from the certificate; a handshake off the
shard's thread and a non-blocking connection on it; speak with the C++ side on every port.

| | rustls | OpenSSL through the `openssl` crate |
|---|---|---|
| Fits a non-blocking shard | Yes: it never touches a socket, the caller moves the bytes | Yes, with the memory buffers C++ uses |
| Unsafe code | None in rustls itself (READ, 0.23.49: `forbid(unsafe_code)`); its cryptography is C and assembly in either provider | A C library behind a wrapper |
| Reading the `snc://` name | Offered by its certificate library (READ, `valid_uri_names`) | Offered |
| Same behavior as C++ | Same protocol, other words in some refusals | The same library and version |
| Brings in | About a dozen crates, and a cryptography provider: aws-lc-rs (its default) or ring | Fewer crates, and our pinned OpenSSL build becomes part of every Rust build |
| Security record | Security fixes in 0.23.45, 0.23.46 and 0.23.47, the last on 2026-12-02 (EXT). As reported, those of 0.23.46 and 0.23.47 concern early data, Brotli, encrypted hello and debug output, which SNC would not use, and hints for the key exchange, which it would | Two open advisories, fixed in 3.5.11, due 2027-01-26 (port authentication, section 8) |
| Speed | Its own project reports it ahead of OpenSSL 3.6.1 in March 2026 (EXT, not independent) | What C++ has: 0.92 to 0.95 of plain throughput on the development VM |

**Recommendation: rustls, if it passes the comparison below. If it does not, I come back to cody with the numbers and
build nothing.** The other end of the wire is OpenSSL, so two different libraries check each other. A second copy of the
same library would hide a shared mistake, and it would put C code at the port that strangers reach first.

**The comparison,** a throwaway program outside the engine, with the limits set before any result:

| Check | Passes if |
|---|---|
| Works with the C++ side, both directions, all six ports, certificates of `tools/snc_certs.sh` | all |
| Every refusal of `test_port_auth` A to C | all refused, none by a crash |
| Throughput of durable deposits, TLS against plain | at most 10% lost (the limit C++ was given) |
| p99 of the same | at most 10% more |
| CPU per handshake with both certificates | no more than 1.5 times OpenSSL's |
| Provider: aws-lc-rs or ring | the one with fewer build tools, unless it fails a line above |

Afterwards the version is pinned with its checksums (`Cargo.lock`, vendored or cached), and CI fails on a new advisory,
the rule OpenSSL has today.

## 7. Attempts to break this

| Attack | Result |
|---|---|
| Build two Rust halves at once and test them with each other | **Rejected.** Both could share a mistake. Each half meets the C++ one first |
| `durable_lsn()` changes its meaning under code that needs the local value | **Real.** A checkpoint that waited for the standby would never end while it is away; a standby that acknowledged by the pair's value would wait for itself. A2 lists each use, and a broken build for each kind must fail |
| A dialed connection reaches a shard that has since withdrawn or been promoted | The shard gives each dial a number and closes one it no longer wants |
| A Rust standby gets a record of a type it does not know (a clustered C++ primary) | It must not acknowledge what it cannot serve. The link ends by name; clusters are Stage 5 |
| A Rust node is stricter with damaged directories than C++ | It then does not start and the other node serves. That is availability, not a wrong answer; mixed pairs run with damaged directories in D3 |
| The process ends where C++ answers `E_NO_MEMORY` (S1-3) | In a pair that is a failover. A client with a session resends and gets one result; without a session the outcome is in doubt, as for any lost connection. C runs it |
| A primary paused longer than its lease, then continued | It must refuse before it looks at the session. D1 stops and continues the process between any two requests |
| Changing the engine at a restart in a pair | The formats are equal and tested one node at a time (Stages 1 to 3). A pair is not, hence the fourth mixed mode |
| The witness model proves a wrong model | It does not replace `test_sync_readiness` and `test_ready_order`, which run real processes |

**Not run and not claimed:** power loss with two nodes, several machines, the R640, a kernel or VM pause that hides time
(AFR-G-46), old and new witnesses mixed.

## 8. Questions

Codex and Duet: please answer yes, no or defer for each. *cody* marks what changes a contract, C++, or needs a go.

| # | Question | Recommendation |
|---|---|---|
| **S4-1** *cody* | Go for slices A1 to D3 of section 5, in that order, under the merge rule there? | **Yes**, after the pull request with the last Stage 3 tests is merged (S3-10) |
| **S4-2** *cody* | Bound what a standby takes into memory, in both engines (AFR-R-15)? | **Yes.** No byte changes, and one bad connection can end a standby today |
| **S4-3** *cody* | Leave pairs without witnesses as they are, with their stated limits (section 4)? | **Yes.** One that may go on alone needs an explicit flag, and two nodes alone cannot do better |
| **RB-6** *cody* | Use rustls for the Rust side's TLS if it passes the comparison of section 6? | **Yes.** Without a pass, back to cody |
| **S4-4** | Does every slice, B and TLS included, need Codex besides Duet? | **Yes** |

## 9. Outside sources (EXT)

- rustls 0.23.46, fixes: <https://phoronix.com/news/Rustls-0.23.46-Released>; 0.23.47:
  <https://phoronix.com/news/Rustls-0.23.47>; 0.23.45: <https://www.phoronix.com/news/Rustls-0.23.45-Released>
- rustls performance, first quarter 2026, by its sponsor: <https://www.memorysafety.org/blog/26q1-rustls-performance/>
- versions and dependencies: <https://index.crates.io> on 2026-12-30 (rustls 0.23.49, rustls-webpki 0.103.17, aws-lc-rs
  1.20.0, ring 0.17.14, openssl 0.10.83)
