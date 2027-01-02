# May Rust become the default engine? The plan (RB-7)

Status: **PROPOSED**, for Codex, Duet and then cody. A plan only: it switches nothing and allows no R640 run. Basis:
cody, 2027-01-02 04:20:14 UTC, "Accept all, start the plan" (`handoff/RUST_Build_Owner_Decision.md`). RB-7 asks for
evidence on "mixed-version recovery, rollback, security and measured performance". Labels: RUN, READ, INF.

## 1. What the switch is

One pull request, on its own yes from cody, after which

- the README and the operator documents start the **Rust server and the Rust witness**;
- new engine work is written in Rust. C++ gets only corrections of serious defects, the same in both (RB-2);
- C++ stays built and tested in CI beside Rust, to compare with and as the way back (section 5). What both must keep are
  the written guarantees (`SNC_GUARANTEES.md`), not what C++ happens to do.

The records know only test and lab machines (READ), so no installation has to move on that day.

## 2. What is already shown, and what is not

| Question | Shown | Not shown |
|---|---|---|
| Does Rust behave as C++? | Every Python test that starts a server passes on Rust, but for two: `test_xnode_proc.py x9` needs an old build and was not run, `test_baseline_retry.py q1_blocked` fails on C++ too. Stages 1 to 5 accepted with named open rows | Section 3, gate 1 |
| Can an engine take over the other's data, and back? | One node, 39 rounds in turn with 136,500 account checks (Stage 2). Pairs whose nodes change engine at every start, 210 takeovers (Stage 4). One cluster of both engines (Stage 5) | A whole cluster, witnesses too, that changes engine while it serves, and goes back. An older Rust build beside a newer one |
| Does it stay well for hours? | Runs of minutes | Anything longer |
| Is it safe to expose? | TLS in every port, refusals, limits on what a peer can make it hold, `cargo audit` in CI for the 34 locked packages | Damaged and hostile input on a large scale |
| Is it fast enough? | Shared machines only: a synchronous pair 143,000 to 149,000 deposits/s, C++ 151,000 to 158,000; where the disk is not the limit, one shard 0.84 to 0.97 of C++; recovery from 8 % faster to 34 % slower per record | Anything counted |
| Does it keep its word when the power goes? | 20 of 20 marks on a virtual disk (`dm-log-writes`), every change | A real power cut, for either engine |

## 3. The gates

**Each gate ends as passed, failed or not decided.** Missing or noisy evidence, a fault that was not reached, or a run
that made no progress is *not decided*, and that holds up the switch as a failure does. cody may accept one failed
result of gates 5 and 7 by name. A lost or doubled operation, or two nodes that serve, is never put up for that.

### 3.1 What counts as proof in gates 2, 3 and 6

Balances alone don't prove it: of two equal deposits one can be lost and the other run twice. So one checker serves all
three gates, and every operation is one it can tell from every other:

- **Each operation has its own trace in the data.** Its amount is a power of four that no other open operation on that
  account has, and an account is settled and read before amounts are used again. So each digit of the balance, to the
  base of four, says how often that operation ran. The object's version says how many ran in all (AFR-G-57).
- **The client's log** names each operation before it is sent, and then its answer: done, refused, or not known. It is
  synced outside the machine or the disk that the test breaks. Done means there exactly once, refused means not there,
  not known means at most once. A repeat of the same number belongs to the same operation.
- **Who serves.** A second client asks every node that may have an account, all the time, by one clock: both nodes of a
  pair, and for a slot that moves both groups. It logs when each request was sent and answered, by which group, in which
  term and at which placement epoch. *Within a pair*: once the node of a newer term has answered, an OK of the older one
  to a request sent later is a failure. *Between groups*, whose terms say nothing about each other: once the new group
  has answered for a slot, an OK of the old one to a request sent later is a failure, whatever its value, unless a later
  move took the slot back (AFR-G-37). A value older than one answered before is a failure everywhere. `Watch` in
  `test_move_failover.py` is the start of this.
- **The load** has both kinds of work: transfers between the groups, and numbered deposits that are sent again.
- **Progress.** Each run states beforehand how many operations, takeovers and finished moves it must reach. Fewer is
  *not decided*.
- **The checker is tested first.** It must report: one operation taken out; one doubled; two nodes of a pair that serve
  at once; the old group of a moved slot that serves on, with no term changed and equal values in both groups. It must
  accept a slot that moved away and properly came back. And it must refuse to judge a log with two open operations of
  the same amount on one account, since no balance can tell those apart.

### 3.2 The seven

| | Gate | Passes when |
|---|---|---|
| **1** | **Safety rules without a test** | each row of section 4.1 has a test that passes on Rust, and a build without the rule fails it |
| **2** | **Changing over and back** | a cluster of two pairs and three witnesses with TLS changes from C++ to Rust one process at a time under load, **the witnesses one at a time too**, moves slots, and goes back the same way, 20 times, checked as in 3.1. The certificates are made as the operator documents say, with `tools/snc_certs.sh`: each engine must accept what the other does. Moves are run by the C++ and by the Rust `snc_ctl` in turn, so each engine goes by maps that either tool wrote (the witness does not check a map, S5-5). In half of them the change is broken off: a process is killed in the middle of a slot move, of a takeover, or of its own recovery, and goes on with the other engine. The same for a pair, and for a single node that nobody can repair. And once more between the Rust build that closed Stage 5 (`695466e8`) and the candidate |
| **3** | **Hours, not minutes** | 5 hours on a hosted machine: the same cluster in Rust, a slot move every minute, a kill or freeze every two, checked as in 3.1. **One pair and one witness are never restarted.** Their memory, threads and open files in the last hour are within 5 % of the second hour. Processes that were restarted are compared at the same age. Every process that may restart gets a new certificate once, by the documented way: new files, then a restart, one node at a time. **The disk** is watched too: log is kept for a standby that is away and for one being seeded, never more than the stated limits, and it is given back when they are done. The limit of 16 GiB itself is tried once, on a machine that has the room |
| **4** | **Hostile input** | see 3.3 |
| **5** | **Speed** | on the R640, by the rules of `RUST_CXX_COMPARISON_PLAN.md` 5.4, each cell is valid and the limits of section 6 hold |
| **6** | **Power** | see 3.4 |
| **7** | **The papers** | README, REPLICATION, CLUSTER, CONTROL_PLANE and BACKUP_RESTORE are followed step by step with Rust programs only. A new page tells how to change over and how to go back, witnesses included. It is followed on the directories that gate 2 leaves, the cluster serves on afterwards, and a backup taken before and one taken after are restored with each engine |

**What the results hold for.** The candidate is one commit, and so is the C++ build of the way back; each result names
both with the checksums of the programs. A later change of the engine repeats the gates it touches. The result says
which and why, and gates 2 and 3 are always among them.

### 3.3 Gate 4, hostile input

Each reader of bytes from a socket or a disk, in the server, the witness and the Rust `snc_ctl`: client, admin,
replication, seed, node link, witness and placement map; log, checkpoint, superblock. Our own test, no new package, 10
million inputs each, made from real ones. What is expected is decided before each input runs:

| Input | Expected |
|---|---|
| changed, and its checksum is now wrong | refused, or read as the torn end of the log where the format says so |
| changed, and its checksum made right again | the rule of that field: taken if the value is allowed, refused if not |
| cut short, too long, or in the wrong order | refused, or waited for up to the stated time limit |

After each batch the protected state (objects, sessions, term, map, leases) is the same as before, but for the inputs
that were to be taken. A refusal that closes the connection, or a start that ends with its stated exit code, is a clean
refusal. A panic, an abort without such a reason, a loop past the time limit or memory above the stated limit is a
failure. A reader without its checks must fail the test.

### 3.4 Gate 6, power

The R640 loses power while writes are under way, 10 times with Rust and 5 times with C++: one node each time, and no
second copy that could repair it. The client and its log (3.1) run on another machine.

- The management controller cuts the power. The cut counts if the drive's own count of unexpected power losses went up,
  and if the log shows operations under way at that moment. If the drive has no such count, cody pulls the plug.
- After the start, and before anything else writes, every operation is compared with the log.
- **Known and not hidden:** if the newest flush itself is damaged on the disk, one copy can't tell that from a write
  that never finished (AFR-D-02). If a cut shows a loss there, it is a loss and the gate fails. Ten cuts without one
  don't prove that it can't happen.

## 4. Gate 1, row by row

### 4.1 A test is required

The four of S5-8: `guarantee.AFR-G-38`, `guarantee.AFR-G-64`, `contract.shard.withdraw.links-closed`,
`contract.engine.wait-lsn.withdrawn`.

From Stages 0 to 4, found by reading the reasons of every open row:

| Row | What no test shows |
|---|---|
| `contract.snc_server.witness.recorded-first` | no authority before it is recorded, after a promotion |
| `contract.snc_server.witness.not-ready-at-start` | NOT READY before READY, after a promotion |
| `contract.shard.authority.before-load`, `contract.shard.check-order.authority-first` | the answer of a node without authority when its queue, budget or ring is full |
| `contract.engine.start.role-written-late` | the role is there before a new directory's first superblock |
| `contract.seed.serve.no-checkpoint` | a primary without a checkpoint refuses a seed |
| `contract.paxos.self-serialised` | one witness runs one proposal at a time |
| `contract.storage.new-dirs-synced` | each new directory is synced into its parent before it is used |
| `contract.snc_server.start.empty-primary` | without `--control` the witnesses are asked only with `--rejoin` |
| `guarantee.AFR-G-60` | a repeat gets its first answer before `E_MIGRATING` |
| R-RL-2 T11 of AFR-R-35, no row of the list | a primary that becomes a standby syncs in the right order. `bench/durability/role.py` cuts the power there on C++ only |

### 4.2 Settled by reading, no test required

The guarantees that waited for a later stage were read again now that all are in (READ, at `695466e8`). AFR-G-21,
AFR-G-59 and `contract.engine.promote.checks-before-change` are shown. For AFR-G-01, 02, 05, 08, 13, 15, 27, 28, 31, 33,
35 and 55 C++ has the open part too: they stay open as they are, since the switch makes them no worse. That holds too
for AFR-G-32, 34, 40, 41, 43 and 63. No row was found where Rust does something less safe than C++.

The other open rows are numbers, words of log lines, counters and things only the C++ library can reach. They don't
hold up the switch.

## 5. Tools, libraries and the way back

| Part | Proposal |
|---|---|
| `snc_ctl` and its move driver, 1,600 lines at most | **write in Rust before the switch.** Even one node with witnesses needs `snc_ctl lease-authority` for its first start, so without it a Rust install still needs the C++ build and OpenSSL beside rustls. `test_move_failover.py` and the driver's other tests run with both tools, each against both engines and a mixed cluster |
| C++ client library | stays. The bytes are the same, so it works with Rust today. A Rust one is written when an application needs it |
| The C++ engine inside a program (`snc.h`) | stays C++ only. Nothing uses it but our tests and measurements |
| `--pages` (huge pages) | stays refused. No R640 profile of ours uses it. Built only if gate 5 shows a need |

**The way back** is: stop a Rust process, start the C++ one on the same directory. It works as long as both write the
same bytes. So **no format of the disk or the wire changes until cody ends the way back by a decision of its own**, and
CI keeps testing both directions until then.

The same bytes are needed for that, but they don't show that it works. Gates 2 and 7 do, and only for the builds they
name. There is no way back to a build that writes no `io_fence` record: that is forbidden for C++ already (AFR-R-49).

## 6. Gate 5, the limits

Frozen in a criteria file with its checksum before the first counted run. Each is Rust's median over C++'s, 5 runs each,
in turn. A cell is never left out because it is bad, and one that is noisy, void, missing or has too few samples is *not
decided*.

| Measured | Limit |
|---|---|
| Operations per second, durable: one shard, and all shards of one processor; deposits, half reads, transfers; few and many requests under way | at least 0.90 |
| The same for a synchronous pair, over TLS and without | at least 0.90 |
| Time of 99 % of the answers, at 70 % of the slower engine's speed | at most 1.25 |
| Time to start again after a kill, per million records, and from a checkpoint | at most 1.25 |
| Memory for a million objects | at most 1.10 |
| Longest pause of a slot that moves | at most 1.25 |

Why not "as fast as C++": correctness comes before speed (ADR-RUST-001), and below 0.95 we look for the reason anyway.
Why not less: a tenth is what one later improvement can win back (INF). Both nodes of a pair run on the one R640 and
share its disk, so the pair's numbers compare the engines and promise nothing about two machines.

## 7. The steps

| | Step | Needs |
|---|---|---|
| 1 | Gate 1, the tests | the go of RD-6 |
| 2 | `snc_ctl` in Rust: first the short commands, then the move driver | the go of RD-6, and RD-3 |
| 3 | The checker of 3.1 with its own test, then gates 2, 3 and 4 on hosted machines | the go of RD-6 |
| 4 | Gate 7. The harness and criteria of gates 5 and 6, tried on hosted machines | the go of RD-6 |
| 5 | One R640 visit: gate 5 (about 5 hours, can stop between cells), gate 6 (about 2 hours, with a second machine for the client) | **a card of its own** |
| 6 | The result, and the question whether to switch | **a card of its own** |

Steps 1 to 4 are about 10 pull requests. Stage 5 had 10 and took a day and a half, mostly CI and reviews, so 3 days or
so are likely (INF). A defect found on the way is corrected in Rust in its slice. In C++ it goes to cody first, as until
now.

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
| **RD-2** *cody* | One switch for single nodes, pairs and clusters together? | **Yes.** RB-7 kept clusters back until they were built. They are, and gates 2 and 6 cover the single node and the pair by themselves |
| **RD-3** *cody* | `snc_ctl` with its move driver in Rust before the switch; client library and in-program engine stay C++? | **Yes** |
| **RD-4** | The limits of section 6? | **Yes** |
| **RD-5** *cody* | Keep the way back open after the switch, so no change of format until cody ends it? | **Yes.** It is the only quick answer to an error found late |
| **RD-6** *cody* | Go for steps 1 to 4: hosted machines only, Rust slices merging on green CI with both approvals and without a tap, as in Stage 5? | **Yes.** The R640 visit and the switch each come back as their own question |
