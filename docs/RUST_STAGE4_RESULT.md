# Rust Stage 4 result: two nodes as a pair

Status: **DRAFT.** Numbers marked `?` wait for the judging of the behavior list.
Plan: `RUST_BUILD_PLAN.md` section 4. Design: `RUST_STAGE4_DESIGN.md`. Labels: RUN, READ, INF.

## 1. What a Rust pair does now

Two Rust servers do what a C++ pair does: one serves, the other holds a full copy and takes over. An OK stands for two
copies. A new node is seeded from the other one, a returned node starts only as what the witnesses say it is, and every
port can use TLS. **The two nodes, and the witnesses, may each be C++ or Rust**, and a node can change engine at any start.

Still refused by name with exit 3: clusters and slot moves (Stage 5). C++ stays the default engine (RB-7).

| Slice | Pull request |
|---|---|
| A1 standby, A2 primary | 897, 904 |
| B seeding, C promotion and reads on a standby | 905, 908 |
| D1 leases and readiness, D2 and D3 guarded promotion and starts | 910, 911 |
| E1 to E3 TLS (rustls, the first outside library) | 913 |
| Corrections in C++, by cody's yes | 900 (memory limit of a standby, no standby without a data directory), 907 (writes confirmed too early; no primary whose standby cannot be used), 916 (D-19, D-20, D-22, D-23, D-25), 921 (D-26, D-27; D-28 in both engines) |

## 2. The exit criteria

| Criterion | State |
|---|---|
| Failover, partition and restart suites pass for the pairs Rust/Rust, Rust/C++ and C++/Rust, with witnesses of either engine and without | yes. 17 process suites with C++ witnesses, the outage and TLS suites among them, each in four ways: C++ first, Rust first, and both with nodes that change engine at every start; all pass. Rust pairs also with Rust witnesses and in TLS mode. Seven of the suites run in CI on a pair that changes engine. Without witnesses: `takeover.rs`, `primary.rs`, `standby.rs`, `seed.rs` |
| Every behavior of the list has a test on both engines, or an exemption | ? of ? rows, section 3 |
| Nothing acknowledged is lost in a takeover | 210 takeovers under transfers and numbered deposits, 101 of them cut short once by a kill: every balance exact (`takeover.rs`, 70 rounds each with Rust first, C++ first, and nodes that change engine at every start) |
| Never two nodes that serve | the witness talk in every order against a model: 11 million states, each of eight rules shown to be needed (PR 910) |
| Seeding cut at any step | the new node killed at every step, both engines as source and target (PR 905) |
| `dm-log-writes` repeated | green in CI at each head |
| Broken builds are caught | 396 planted, 345 caught, section 2.1 |
| No open ledger row | AFR-R-15 is closed in both engines. AFR-R-10 to 13, 19, 31 and 55 stay as decided. The defects of C++ that this stage found (D-19, D-20, D-22, D-23, D-25 to D-28) are corrected, section 4 |
| Codex and Duet at each exact head | yes. They held 904, 905, 908, 910, 911 and 921 at least once; each finding was real, is corrected and has a test. Where main was taken in after an approval, the unchanged difference is shown on the pull request |

### 2.1 Broken builds that no test caught

| PR | Caught | What the others are |
|---|---|---|
| 897 | 21 of 21 | |
| 900 (C++) | 8 of 8 | |
| 904 | 38 of 40 | change nothing that can be seen |
| 905 | 46 of 54 | 3 leave out a flush that only a power cut shows; 2 cover each other; 3 cost a second seed, a leftover checkpoint, or a check that no test disk fails |
| 908 | 54 of 66 | second checks of what the Hello has checked; order inside a promotion; two STATUS numbers |
| 910 | 43 of 53 | time only, or which of two refusals a request gets in one moment |
| 911 | 88 of 100 | time only; a flush that only a power cut shows; a change between two looks at the same thing |
| 913 | 47 of 54 | 4 are second checks of what another check refuses; a kept connection whose peer's certificate has expired, which is never kept in its last 30 days; 2 cost a moment only |

Each is named in its pull request.

## 3. The behavior list

? of ? rows tagged Stage 4.

## 4. Differences between the engines

Defects of C++ that the Rust work or its reviews found. All are corrected, with a test that runs on both engines. The first
one could lose a confirmed write in a takeover, the others could not.

| | What C++ did | Corrected in |
|---|---|---|
| D-21 | took how far a standby's log goes as a confirmation before its last record was checked | 907 |
| D-19 | could remove log that a node being seeded still needs | 916 |
| D-20 | a late NOT READY could be chosen after READY: no failover until the standby was away once more | 916 |
| D-22 | took the seed of another space, if the other end offered it | 916 |
| D-23 | with `--standby-reads`, a standby that restarted with less could show old data until it had caught up | 916 |
| D-25 | refused one numbered request and ran the next of that connection; the refused one, sent again, read as decided | 916 |
| D-26 | took a standby that stores slowly for a silent one | 921 |
| D-27 | `--rejoin`, started by mistake beside a running server, moved its directory away. Rust had this too until PR 911 | 921 |
| D-28 | could remove log that a standby still needs while it is away. Rust had this too | 921 |

What is left are differences in numbers and words, not in what is stored or answered:

| | C++ | Rust | State |
|---|---|---|---|
| D-24 | `intake_window_waits` counts each stopped emit | counts each parcel that leaves some behind | a count of tries |
| | a silent connection to the seed port holds up other seeds for 60 s | 1 s | READ |
| TLS | OpenSSL's alert numbers and two start texts | rustls's | exit status and file name are the same |

Speed, on a shared machine with 4 CPUs, for orientation only: a synchronous pair 143,000 to 149,000 deposits/s in Rust and
151,000 to 158,000 in C++ (PR 904). TLS costs Rust 4.8 % and C++ 4.6 % of the deposits/s
(`experiments/rustls_comparison/README.md`).

## 5. Limits of this result

- **Not run and not claimed:** a power cut with two nodes, nodes on several machines, the R640, a paused virtual machine,
  witnesses of an old and a new version together.
- Pairs without witnesses keep their stated gaps (S4-3): promotion there has no proof, and a primary that may go on alone
  can lose what it acknowledged.
- Defects that both engines share stay hidden from a comparison, except where the model or the contract shows them.

## 6. For Codex, Duet and cody

Each question asks for yes, no or defer.

| # | Question | Recommendation |
|---|---|---|
| **S4-5** | Accept the differences of section 4 that are left? | **Yes.** None changes what is stored or what a client is told about its data |
| **S4-6** *cody* | Accept Stage 4 with the open rows of section 3? | ? |
| **S4-7** *cody* | Go for the design of Stage 5 (clusters and slot moves)? Design only | **Yes.** No code starts before the design is reviewed and accepted |

**R640.** One visit for Stages 1 to 4 together is still my recommendation. It blocks no code and is not part of these
questions.
