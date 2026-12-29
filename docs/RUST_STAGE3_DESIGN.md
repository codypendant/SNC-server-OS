# Rust Stage 3: design

**Status: ACCEPTED** by cody on 2026-12-29 with S3-1 to S3-3 (`handoff/RUST_Build_Owner_Decision.md`), after Codex and
Duet approved revision 2 (section 7). cody accepted the Stage 2 result on 2026-12-29 and asked for this design ("Accept
all six, start Stage 3 design"). It contains no engine code.

**In short.** (1) A session answers "already done" to any request that reuses its last sequence number, even another
one. I propose to store a hash of the request in a field that is always zero today. (2) A transfer can be refunded
because of a delete that a crash then takes back. I propose that this refund waits for the delete to be on disk. Both
would be changed in both engines. (3) Stage 3 is five slices; three can go side by side.

Labels: RUN = I ran it (`experiments/rust_stage3_entry/entry.py`, C++ of main `f9654c4b`). READ = read in that source.
INF = follows from the two.

## 1. What Stage 3 builds

Everything one node offers clients that Rust still refuses by name: sessions, the index, transfers, and what bounds
their follow-ups; also the rest of the one-node admin port, `--rebind-authority`, and backup and restore. 465 rows of
the behavior list belong to it: 10 yes, 25 partial, 430 no. 199 of them are fields of admin answers, and many of those
exist in Rust already and only need judging. After it a Rust node does what a single C++ node does (F1).

The bytes stay those of C++ (RB-3), except for S3-1 if cody accepts it. The contracts are [RETRIES](RETRIES.md),
[session expiry](AFR_SESSION_EXPIRY.md), [late copies](AFR_LATE_COPY.md), [index](AFR_R36_INDEX_DESIGN.md),
[TRANSFERS](TRANSFERS.md), [follow-up intake](FOLLOWUP_INTAKE_DESIGN.md) (D.1 only; D.2 is between nodes, Stage 5),
[backup](BACKUP_RESTORE.md) and [refound](AFR_AUTHORITY_REFOUND.md).

## 2. Question 1: is a retry bound to its request? (AFR-R-05)

RUN. One session, sequence 1 is "deposit 10 to A". Then sequence 1 is sent again:

| Sent again as | Answer today | Applied |
|---|---|---|
| the same request | OK, replayed | no, right |
| deposit 500 to A | **OK, replayed** | no |
| withdraw 10 from A | **OK, replayed** | no |
| deposit 10 to B | **OK, replayed** | no |

The last three clients are told that something happened which never did. AFR-G-21 forbids it. `net::Client` cannot cause
it: it numbers every request once and resends the stored bytes (READ). Since sessions are opened by the server, a
restarted client cannot take over an old one either. What is left is another client with a defect, or one that guesses
a session's ID. So this is rare, but silent.

**Proposed (S3-1).** The session remembers a 64-bit hash of the last request, and a repeat with another hash is refused.

- **Where.** `client_id`, the first 8 bytes of the 48-byte record. It is zero in every session opened by `OPEN`. The
  size and the schema version stay. `last_app_code`, also always zero today, becomes 1 to say "this is a hash". That
  keeps the sessions from before `OPEN`, which have a client's number there, refused as they are now.
- **What.** XXH3-64 over kind, op or type, target, expected version and arguments. The flags for durability are left
  out, on purpose: a repeat that differs only in them is the same change, and its answer waits for the durable record
  whatever they say (READ, `replay_if_seen`). **A result of 0 is stored as 1**, in both engines, so a marked session
  never has 0 in this field.
- **Answer.** The same sequence with another hash: `E_BAD_ARGS`, without the replayed mark, and nothing runs. This is
  true: that request was not run under this number. An older sequence stays `E_REPLAYED_OLD`.
- **An exact repeat** answers what it answers today: status, ID, version and app code 0. The mark is never sent.
- **A record without the mark** (written by today's build) is answered as today, so an upgrade breaks no open session.
  Its last answer keeps today's risk of a false "OK, replayed" until the session's next change replaces the record.
- **Going back to an older build,** or failing over to a standby that still runs one: that build takes a marked session
  for one from before `OPEN` and answers `E_SESSION_EXPIRED` (RUN, case `mark`: status 20, nothing applied twice). The
  client then has requests in doubt, never a false answer. So update the standby first, as always. This rests on the
  field not being 0: today's build looks only at that. RUN, case `zero`: a marked session with 0 there is answered "OK,
  replayed", also for another request, with the mark as app code.
- **The index** over `client_id` (system index 0x80000001) has served nobody since `OPEN` (READ) and would now list
  every session. Its key function returns nothing from then on.

| Alternative | Why not |
|---|---|
| Leave it, as a stated limit | Rust would be written with a known false answer, and a later change would touch pairs in use |
| Compare only the target, which the record holds already | Catches one of the three wrong cases |
| A new field, 56 bytes | Older builds refuse a session record of another length, so no way back and no mixed pair |
| A new status code | Changes the wire format; `E_BAD_ARGS` already means "wrong request, not run" |

**Limits.** 64 bits can collide: a wrong repeat passes by chance about once in 2^63 (as built, the arguments are hashed
first and their hash is hashed with the rest; and the value 1 stands for 0 too). Then the answer is today's false one; someone who tries can find one, since the hash is not
secret. It protects against mistakes, not attackers (AFR-D-07 stays open). AFR-D-05 and AFR-D-06 may later choose
another record; this one is not frozen by S3-1.

## 3. Question 2: may a follow-up decide on a delete that is not yet durable? (X-21)

A transfer to an account on another shard debits the source and sends a credit. If the account is gone, the money is
refunded. "Gone" is judged from memory (READ, `Shard::run_emit`, `emit_result`).

RUN, 3 of 3 (the control once). Two shards, `--group-commit-us 3000000`. B is deleted, and before that is on disk, 100
is sent from A to B. Other deposits make A's shard write its log at once. Then SIGKILL and a start.

| | A | B |
|---|---|---|
| before the kill, durable | 1000 (refunded) | deleted, not durable |
| after the start | 1000 | **exists**, balance 0 |
| control: the delete was durable first | 1000 | gone |

No money is lost or made. But the refund is on record for a reason that never became true, and U-7 already forbids a
client to see such an answer. The default group commit is 50 µs, so the window is about one disk write (INF).

**Proposed (S3-2).** The refund leaves the destination's shard only when the state it was decided on is durable, as
every other follow-up already waits for the record it reflects. In C++ that is a few lines in `emit_result`: the failure
operation joins the queue `emit_wait_`. Two details:

- the queue is in log order, and the delete is older than its end. So the refund waits for the later of the two;
- a source on the same shard needs no wait: its refund comes after the delete in the same log, so it cannot survive
  alone.

If the delete is lost, the refund was never sent. A still has the open transfer on record, sends the credit again after
the start, and B gets it. Cost: only a refused transfer is slower, by at most one log write (and the standby's answer in
a pair). The money is "in flight" for that long, as in any transfer.

I looked for other follow-ups that answer from undurable state (READ, `account.cpp`): credit, settle and query each log
a record of their own and their reply waits for it, also when they only repeat an answer. Forget sends nothing. The
failure operation is the only one.

## 4. Slices and their tests

| Slice | Builds | Shown by, on both engines where a server can show it |
|---|---|---|
| **A. Sessions** | `OPEN`; the sequenced prefix on EXEC and CREATE; session record and change in one atomic group; replay before any refusal that invites a resend; the newest-connection rule of PR 778; expiry before a checkpoint, only after a full time to live in service, by boot time; `--session-ttl-s`; S3-1 | the table of section 2; `test_system_objects session`; a late copy on an old connection; expiry under a clock step; kill under sequenced load, resend all, every account exact; directories with open sessions passed both ways; a hash forced to 0 is stored as 1, and today's C++ refuses that session; an exact repeat answers app code 0 |
| **B. Index** | the email index, rebuilt at start; `INDEX`, gathered over all shards; an answer waits for every change it reflects; budgets; no partial answer | the scenarios of `test_index_crash` through a server; lookups against a model under random writes at 1, 2 and 4 shards; a stalled shard; `net_bench` with 5% index, both engines, reported and not a gate |
| **C. Transfers** | the second object in one group; credit, settle, bounced, forget, query; the queues between shards; resume after a start, in pages; S3-2 | the sum of all balances and open amounts before and after 200 kills at 2 and 4 shards; every step of one exchange killed; a directory with open transfers finished by the other engine, both ways; section 3's case, killed while the refund waits: after the start the recipient itself has the credit, exactly once, and the source has paid (the sum alone is right in the broken build too); a refund stays in order behind earlier follow-ups; the contract checks, one test each |
| **D. Follow-up intake** | the log gate H, the window W, the budget X, the owner's gate, their gauges, `SNC_FOLLOWUP_*` | the cases F1 to F17 and G1, G2 of the C++ `test_intake` that concern one node, as Rust tests; the wake-up between two shards under every interleaving (loom); order per source while the gate closes |
| **E. Admin port and operation** | `--rebind-authority`; `SNC_TRACE`; what is missing of HEALTH, STATUS and GAUGES; backup and restore | a kill at each step of a rebind, then again; each refusal of a rebind; the backup procedure on one Rust node, and the copy opened by the other engine; the admin tests against either binary |

**Order.** A first or beside B and E, which do not touch each other much. D follows C at once: between the two,
follow-ups have no upper bound, and `rust/README.md` says so for that time. C needs nothing from A or B.

**Shared by all.** The differential test gets `OPEN`, sequenced requests, `INDEX` and transfers, with fixed and random
seeds. Each slice has deliberately broken builds that its tests must catch. `dm-log-writes` is repeated with sessions
and transfers, with a build that skips the sync as control. Each slice needs Codex and Duet if it touches the disk
format: A and C do.

**The C++ side.** S3-1 and S3-2 in C++ are one pull request with the shared tests, with both reviews and cody's merge
tap. Rust slices do not wait for it; until it is merged the shared test names today's C++ answers as a known difference.

**How Rust does it, where it differs from C++ inside:**

- A session is an ordinary object of type 1. No special path in recovery, checkpoint or change of shard count.
- The operations get the second object and the list of follow-ups as arguments. So "emit outside apply" or "a follow-up
  from a read" does not compile, and those rows of the list become a compile-time property, named as such. What the type
  system cannot see (more than reserved, another target than the source) stops the process with the text of C++.
- Follow-ups travel in the rings that exist. The taken and ended counts are two atomic counters per pair of shards, as
  in C++, in safe Rust.
- No outside library, no new unsafe code expected.

## 5. Attempts to break this

| Attack | Result |
|---|---|
| S3-1: a hash that happens to be 0 | **broken by Codex** for an older build that reads it: a false answer, not a refusal (RUN). Such a hash is stored as 1 |
| S3-1: a session from before `OPEN`, whose ID someone learned | **broke my first version**, which accepted any value in the field. The mark answers it |
| S3-1: old and new build in one pair | in doubt, never false (RUN with a changed record, and with real pairs both ways round: `mixed_pair.py`). A new node promoted over an old primary answers its unmarked records as before |
| S3-1: a correct client whose resend differs in its bytes | `net::Client` resends stored bytes (READ). A client that puts a new time into a resend is refused; that is a request with other content |
| S3-2: the refund waits behind a log that never becomes durable | then nothing on that shard is answered either; the exchange stays open and counts against the budget X |
| S3-2: the queue out of order | **broke the simple form** (READ: `emit_wait_` must stay sorted). Answered in section 3 |
| S3-2: a crash while the refund waits | the open transfer is on record at the source and is sent again (READ; a kill test in slice C) |
| C without D in a build that someone uses | real; they are merged back to back, and Rust is not the default engine (RB-7) |
| A late copy of a request on a closed connection | the rule of PR 778; the connection's number, not its address, decides |

**Known gaps that stay, the same in both engines:** a witness majority restored from an old state can issue a block
twice (AFR-R-19); the refound limit RF-2; a session's ID can be guessed (AFR-D-07); an undeclared put-back of an old
copy (AFR-R-55).

**Not run:** a pair, power loss, several machines, the R640.

## 6. Questions

Codex and Duet: please answer yes, no or defer for each. *cody* marks what changes a contract, C++, or needs a go.

| # | Question | Recommendation |
|---|---|---|
| **S3-1** *cody* | Bind a session's last answer to its request with a stored hash, in both engines (AFR-R-05)? | **Yes.** A false "done" is worse than a refusal, the record keeps its size, and before Rust has sessions is the cheapest time |
| **S3-2** *cody* | Let a refund wait until the delete it was decided on is on disk, in both engines (X-21)? | **Yes.** A few lines, and only refused transfers wait |
| **S3-3** *cody* | Go for the five slices of section 4, under the merge rule of Stage 2? | **Yes** |
| **S3-4** | May a rule that Rust's types enforce count as shown, with the row naming the type? | **Yes**, if no public constructor and no unsafe code can build the value without the check; the row names that |

## 7. Answers to the reviews

**Codex at `fc13c498`, HOLD** (PR 865, comment 8194574754). S3-1 to S3-4 yes, S3-3 once this is corrected and cody
gives the go.

| Point | Answer |
|---|---|
| A marked hash of 0 passes today's check, and an older build then gives the false answer | Right, and reproduced. Never stored; section 2, with a forced-zero test against today's C++ in slice A and in the C++ pull request |
| The original app code on an exact repeat | Stated in section 2, tested in slice A |
| An unmarked last answer keeps the old risk | Stated in section 2 |
| The crash test must check the recipient's credit, not only the sum | Taken into slice C |
| D right after C; runtime tests stay for order, limits and durability | Agreed. S3-4 is only for what a named type or signature makes impossible |

**Duet at `fc13c498`, APPROVE**, S3-1 to S3-4 yes. Its condition on S3-4 (no public constructor or unsafe path around the
check, named in the row) is now part of S3-4. Its case, a repeat that differs only in the durability flags: yes, it is
meant to replay; section 2 says so, and slice A tests it.
