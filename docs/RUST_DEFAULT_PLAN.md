# May Rust become the default engine? The plan (RB-7)

Status: **PROPOSED**, for Codex, Duet and then cody. A plan only: it switches nothing and allows no R640 run.
Basis: cody, 2027-01-02 04:20:14 UTC, "Accept all, start the plan" (`handoff/RUST_Build_Owner_Decision.md`). RB-7 asks for
evidence on "mixed-version recovery, rollback, security and measured performance". Labels: RUN, READ, INF.

## 1. What the switch is

One pull request, on its own yes from cody, after which

- the README and the operator documents start the **Rust server and the Rust witness**;
- new engine work is written in Rust. C++ gets only corrections of serious defects, the same in both (RB-2);
- C++ stays built and tested in CI beside Rust, as the reference and as the way back (section 5).

The records know only test and lab machines (READ), so no installation has to move on that day.

## 2. What is already shown, and what is not

| Question | Shown | Not shown |
|---|---|---|
| Does Rust behave as C++? | Every Python test that starts a server passes on Rust. Stages 1 to 5 accepted with named open rows | Section 3, gate 1 |
| Can an engine take over the other's data, and back? | One node, 39 rounds in turn with 136,500 account checks (Stage 2). Pairs whose nodes change engine at every start, 210 takeovers (Stage 4). One cluster of both engines (Stage 5) | A whole cluster, witnesses too, that changes engine while it serves, and goes back. An older Rust build beside a newer one |
| Does it stay well for hours? | Runs of minutes | Anything longer |
| Is it safe to expose? | TLS in every port, refusals, limits on what a peer can make it hold, `cargo audit` in CI for the 34 locked packages | Damaged and hostile input on a large scale |
| Is it fast enough? | Shared machines only: a synchronous pair 143,000 to 149,000 deposits/s, C++ 151,000 to 158,000; where the disk is not the limit, one shard 0.84 to 0.97 of C++; recovery from 8 % faster to 34 % slower per record | Anything counted |
| Does it keep its word when the power goes? | 20 of 20 marks on a virtual disk (`dm-log-writes`), every change | A real power cut, for either engine |

## 3. The gates

**Each gate is pass or fail.** One that fails stops the switch until the cause is corrected and the gate passes, or cody
accepts that one result by name. A lost or doubled operation, or two nodes that serve, is never put up for that.

| | Gate | Passes when |
|---|---|---|
| **1** | **Safety rules without a test** | each row of section 4 has a test that passes on Rust, and a build without the rule fails it |
| **2** | **Changing over and back** | a cluster of two pairs and three witnesses with TLS, under transfers and numbered deposits, changes from C++ to Rust one process at a time, moves slots, and goes back to C++ the same way, 20 times. Every balance is exact and no acknowledged operation is missing. The same between the Rust build that closed Stage 5 (`695466e8`) and the one to be switched to |
| **3** | **Hours, not minutes** | 5 hours on a hosted machine: the same cluster in Rust, a slot moving every minute, a process killed or frozen every two. Balances exact; memory, threads and open files of each process in the last hour within 5 % of the second hour |
| **4** | **Hostile input** | each reader of bytes from a socket or a disk (client, admin, replication, seed, node link, witness, placement map; log, checkpoint, superblock) gets 10 million damaged versions of real input. No crash, no endless loop, no memory above its stated limit, and nothing damaged is taken as good where a checksum covers it. Our own test, no new package |
| **5** | **Speed** | on the R640, by the rules of `RUST_CXX_COMPARISON_PLAN.md` 5.4, the limits of section 6 hold |
| **6** | **Power** | on the R640, the machine loses power under load 10 times with Rust and 5 times with C++. After each, every acknowledged operation is there. The machine's management controller cuts it, and a cut counts only if the drive's own count of unexpected power losses went up. If the drive has no such count, cody pulls the plug |
| **7** | **The papers** | README, REPLICATION, CLUSTER, CONTROL_PLANE and BACKUP_RESTORE are followed step by step with Rust programs only, and a page tells how to change over and how to go back |

## 4. Gate 1, row by row

The four that Codex and Duet named for Stage 5: `guarantee.AFR-G-38`, `guarantee.AFR-G-64`,
`contract.shard.withdraw.links-closed`, `contract.engine.wait-lsn.withdrawn`.

From Stages 0 to 4, found by reading the reasons of every open row:

| Row | What no test shows |
|---|---|
| `contract.snc_server.witness.recorded-first` | no authority before it is recorded, after a promotion |
| `contract.snc_server.witness.not-ready-at-start` | NOT READY before READY, after a promotion |
| `contract.shard.authority.before-load`, `contract.shard.check-order.authority-first` | the answer of a node without authority when its queue, budget or ring is full |
| `contract.engine.start.role-written-late` | the role is there before a new directory's first superblock |
| `contract.seed.serve.no-checkpoint` | a primary without a checkpoint refuses a seed |
| `contract.paxos.self-serialised` | one witness runs one proposal at a time |
| `contract.storage.new-dirs-synced` | each new directory is synced into its parent |
| `contract.engine.promote.checks-before-change`, `contract.snc_server.start.empty-primary` | the parts that waited for Stage 5. Perhaps only a new reading |

And one new reading of the guarantees that waited for a later stage, now that all are in: AFR-G-01, 02, 05, 08, 13, 15,
21, 27, 28, 31, 33, 35, 55, 59 and 60. Where only Rust's side is not shown, it gets a test here. Where C++ has the same
gap, the row stays open as it is: the switch makes it no worse. That holds too for AFR-G-32, 34, 40, 41, 43 and 63.

The other open rows are numbers, words of log lines, counters and things only the C++ library can reach. They don't
hold up the switch.

## 5. Tools, libraries and the way back

| Part | Proposal |
|---|---|
| `snc_ctl` and its move driver, 1,600 lines at most | **write in Rust before the switch.** Even one node with witnesses needs `snc_ctl lease-authority` for its first start, so without it a Rust install still needs the C++ build and OpenSSL beside rustls. The C++ tests of the driver run against both |
| C++ client library | stays. The bytes are the same, so it works with Rust today. A Rust one is written when an application needs it |
| The C++ engine inside a program (`snc.h`) | stays C++ only. Nothing uses it but our tests and measurements |
| `--pages` (huge pages) | stays refused. No R640 profile of ours uses it. Built only if gate 5 shows a need |

**The way back** is: stop a Rust process, start the C++ one on the same directory. It works as long as both write the same
bytes. So **no format of the disk or the wire changes until cody ends the way back by a decision of its own**, and CI
keeps testing both directions until then.

## 6. Gate 5, the limits

Frozen in a criteria file with its checksum before the first counted run. Each is Rust's median over C++'s, 5 runs each,
in turn. A cell is never left out because it is bad.

| Measured | Limit |
|---|---|
| Operations per second, durable: one shard, and all shards of one processor; deposits, half reads, transfers; few and many requests under way | at least 0.90 |
| The same for a synchronous pair, over TLS and without | at least 0.90 |
| Time of 99 % of the answers, at 70 % of the slower engine's speed | at most 1.25 |
| Time to start again after a kill, per million records, and from a checkpoint | at most 1.25 |
| Memory for a million objects | at most 1.10 |
| Longest pause of a slot that moves | at most 1.25 |

Why not "as fast as C++": correctness comes before speed (ADR-RUST-001), and below 0.95 we look for the reason anyway. Why
not less: a tenth is what one later improvement can win back (INF). Both nodes of a pair run on the one R640 and share its
disk, so the pair's numbers compare the engines and promise nothing about two machines.

## 7. The steps

| | Step | Needs |
|---|---|---|
| 1 | Gate 1: the reading, then the tests | the go of RD-6 |
| 2 | `snc_ctl` in Rust: first the short commands, then the move driver | the go of RD-6, and RD-3 |
| 3 | Gates 2, 3 and 4 on hosted machines | the go of RD-6 |
| 4 | Gate 7. The harness and criteria of gates 5 and 6, tried on hosted machines | the go of RD-6 |
| 5 | One R640 visit: gate 5 (about 5 hours, can stop between cells), gate 6 (about 1 hour) | **a card of its own** |
| 6 | The result, and the question whether to switch | **a card of its own** |

Steps 1 to 4 are about 8 pull requests. Stage 5 had 10 and took a day and a half, mostly CI and reviews, so 2 to 3 days
is likely (INF). A defect found on the way is corrected in Rust in its slice. In C++ it goes to cody first, as until now.

## 8. What this plan does not promise

- Two machines, a real network between them, and machines under other load are not tested, for either engine.
- Errors that both engines share stay hidden from a comparison.
- Gates 2 and 3 find what happens often. They are no proof for what is rare; that is the work of the models of Stages 4
  and 5.
- Gate 6 speaks for the R640's drive only.

## 9. For Codex, Duet and cody

Each asks for yes, no or defer.

| # | Question | Recommendation |
|---|---|---|
| **RD-1** | Are the seven gates of section 3, with the rows of section 4, what has to be shown, no more and no less? | **Yes** |
| **RD-2** *cody* | One switch for single nodes, pairs and clusters together? | **Yes.** RB-7 kept clusters back until they were built. They are, and the gates test them |
| **RD-3** *cody* | `snc_ctl` with its move driver in Rust before the switch; client library and in-program engine stay C++? | **Yes** |
| **RD-4** | The limits of section 6? | **Yes** |
| **RD-5** *cody* | Keep the way back open after the switch, so no change of format until cody ends it? | **Yes.** It is the only quick answer to an error found late |
| **RD-6** *cody* | Go for steps 1 to 4: hosted machines only, Rust slices merging on green CI with both approvals and without a tap, as in Stage 5? | **Yes.** The R640 visit and the switch each come back as their own question |
