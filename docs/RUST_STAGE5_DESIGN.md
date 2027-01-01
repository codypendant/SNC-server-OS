# Rust Stage 5: design

**Status: ACCEPTED** by cody on 2027-01-01: "Accept all, start Stage 5" (S5-1 to S5-4; S5-5 waits;
[owner record](handoff/RUST_Build_Owner_Decision.md)). The conditions of both reviews are on PR 933.

**In short.** Stage 5 lets several Rust pairs form one cluster: each pair owns a part of the data, transfers cross from
pair to pair, and a part can move to another pair while both keep serving. Bytes on the wire and on disk stay those of
C++, so every half meets a C++ other half first. I propose six slices. Reading for this design turned up one C++ defect
that can credit a transfer twice (section 3, reproduced). Rust must not copy it, and I ask to correct it in C++.

Labels: RUN = I ran it (C++ of `a0120fab`; `experiments/rust_stage5_entry/`). READ = read in that source. EXT = an
outside source, listed in section 10. INF = follows from those.

## 1. What Stage 5 builds

509 rows of the behavior list belong to it: 4 yes, 8 partial, 497 no.

| Part | Contract |
|---|---|
| The map: which pair ("group") owns which of the 4,096 slots, from flags or from the control plane; the refusal `E_MOVED` | [CLUSTER](CLUSTER.md), [CONTROL_PLANE](CONTROL_PLANE.md) |
| Links between groups: transfers that cross nodes, counted so that a slow node cannot pile up work elsewhere | [cross-node exchange](CROSS_NODE_EXCHANGE_DESIGN.md) |
| Slot moves on the node's side: seal, copy, stage, activate, undo; follow-ups across a move | [MIGRATION](MIGRATION.md), [staging](MIGRATION_STAGING.md) sections 17 and 18 |
| Serving needs proof; the start barrier of a former standby | [fail closed](MIGRATION_FAIL_CLOSED.md) section 20, [legacy role](LEGACY_ROLE.md) |
| Which directories may join; one source of IDs for all groups | [cluster admission](AFR_CLUSTER_ADMISSION.md), [lease reuse](AFR_LEASE_REUSE.md) |
| TLS on the links, kept connections to the witnesses | [port authentication](PORT_AUTHENTICATION_DESIGN.md), [control connections](CONTROL_CONNECTIONS_DESIGN.md) |

The Rust witness already holds the map and the lease blocks and watches several groups (READ, `serve.rs`,
`snc_rs_witness.rs`).

**Not in it:** what C++ does not have either (several moves at once, repair of a slot without proof, reads forwarded to
the new owner, a copy as a stream); a third copy; Rust as the default engine (RB-7); any R640 run. `snc_ctl` and the C++
client libraries are question S5-3.

## 2. How Rust does it, where it differs from C++ inside

Everything a client, an operator, a witness or another node can see stays as in C++, except section 3.

- **The link protocol is a function without sockets.** In C++ `node_link.cpp` mixes connections, timers, hello, counting
  and quarantine in one class of 1,200 lines. In Rust the state machine takes "connected", "closed", a frame, and the
  time; it gives frames to send, connections to close, and events for the shard. The socket part around it is small. So a
  test can drive two machines through every order of lost, late and doubled connections.
- **One place asks "may this slot be served".** C++ keeps a value per slot that every path reads (`serving`). Rust has the
  same one value and the same pure function that computes it from the map and the slot's record. Requests, creates, index
  answers, follow-ups, resumes, exports and seals ask only that.
- **A shard never dials,** as in Stage 4. The dialing thread also makes the links' connections and their TLS handshake.
- **The control side waits, the shard does not.** The wait for a durable seal, the wait for a staged window and the calls
  to the witnesses run on the control side; a stage is cut into units there and given to the shard one at a time.
- **One lock for map, term, promotion and checkpoint,** the one Stage 4 has.
- **Reused as they are:** the follow-up queues and their budget, the paged pass over all objects, the two-copy rule of
  `durable_lsn`, the lease client, the record of a system object (as the session has), the admin port's kept connections.

No new outside library and no new unsafe code is expected. A slice that needs either says so first.

## 3. A C++ defect found on the way: a transfer credited twice (D-29)

**The rule in C++ (READ, `shard.cpp`, `set_map` and `stale`).** Every follow-up carries the epoch of the map it was sent
under. A node drops one that is older than the last move of its source's or target's slot. It learns "the slot moved" by
comparing the owner in its old map with the owner in its new map.

**The hole.** If a slot moves from A to B and back to A, and a node C goes from epoch 1 straight to epoch 3, both maps
name A. C sees no move and accepts what B sent under epoch 2.

**RUN,** three real C++ servers, the real move driver, 5 of 5: account S on A sends 100 to X on C. C is paused, S's slot
moves to B and back, C goes on. A's copy of the credit is applied, settled and forgotten. Then B's copy arrives and is
**applied a second time: S paid 100, X received 200.** When C adopts epoch 2 in between, the late copy is dropped, 5 of 5.

**What it takes.** The same slot leaves and comes back; the receiving node misses the epoch between (paused, or the
push of the map did not reach it and both moves fell between two reads, one second apart; in the test the transfer and
both moves took about 0.22 s); and one connection is late by more than a round trip. Not run: with standbys, over TLS,
or without the pause.

**Proposed rule, both engines: a map that is more than one epoch newer counts every slot as moved at the new epoch.**
Each commit raises the epoch by exactly one, so a larger step means that something was missed. In C++ it is one condition
in `set_map`; with it 4 of 4 runs are right (RUN, scratch build).

| Attack | Answer |
|---|---|
| It drops follow-ups that were fine | Yes, and none is lost: each node sends all it has not settled again when it adopts a map. That is how a normal move works today (READ, `map_changed`) |
| A sender that still has an older map | Its follow-ups to C are dropped until it adopts the map, within about a second. **If it cannot reach the control plane, its transfers to C wait until it can.** Money waits, none is made |
| Use the arrival on record in the map instead | It names only the last move's epoch, which would do, but only in placement v2, and v1 is the default |
| Accept only follow-ups of exactly the own epoch | Simpler still, but then each move would delay every transfer of the cluster |
| A restart at epoch 3 also knows no history | No old copy can arrive: its connections died with the process, and what a sender still queued for a dead link is dropped (READ, `run_emits`). The model of section 6 tries it |

## 4. Sessions across a move (AFR-R-20, AFR-G-26)

The guarantee is that a repeated request is never applied twice. The register lists it as violated, by reading, from
before a session unknown to a shard was refused. RUN on C++, a numbered deposit whose answer was lost, then a real move:

| The client then sends | Answer | Deposits held |
|---|---|---|
| the same request to the old owner | OK, marked as repeated | 1 |
| a request the old owner never saw, to the old owner | `E_MOVED` | 1 |
| the same request to the new owner | `E_SESSION_EXPIRED`: nothing was run, the outcome is in doubt | 1 |
| the same deposit as a new request of another session, to the new owner | OK | **2** |
| after the slot moved back: the same request to its owner | OK, marked as repeated | not applied again |

So the rule in [RETRIES](RETRIES.md) holds: repeat at the old owner first; only `E_MOVED` from there allows a new request
at the new owner. The fourth line is a client that breaks it.

**Proposal: sessions stay behind, as today** (option "refuse as in doubt" of AFR-D-08). RIFL does it the other way: the
record of a finished request is stored with the object and moves with it (EXT). That gives an answer at the new owner, but
it changes the records and the copy format, and C++ with it. An application that needs its answer after a move keeps a
receipt inside its object, which moves with it. If S5-4 is yes, slice C1 turns the table into a test on both engines and
corrects the register's row.

## 5. Gaps that stay as they are

Each is a stated limit in both engines, and a test pins it where one can.

| Gap | Why it stays |
|---|---|
| The witnesses accept any text as a map (AFR-G-39). A malformed one is refused by every node and tool, so the cluster keeps its last good map but can change nothing until someone writes a good one | A check belongs in both witnesses at once: question S5-5 |
| A slot without proof stays unavailable, and nothing repairs it | Not built in C++. It fails closed |
| A source primary that nobody can reach may go on serving a slot that has moved, in pairs that accept one-copy writes (R08) | Stated in [fail closed](MIGRATION_FAIL_CLOSED.md) section 20 |
| Slots moved under placement v1 have no arrival on record | v1 stays the default until cody decides otherwise |
| One request carries a whole slot; 256 MiB is the end | Same bound on both engines |
| Identity on the links is a checksum of the cluster's shape, not of its name (AFR-G-64); TLS adds the name | The wire stays v2 |

## 6. Slices and their tests

"Half against half" means that a Rust node first joins C++ nodes in one cluster.

| Slice | Builds | Shown by |
|---|---|---|
| **A. The map** | `--cluster`, `--group`, `--member`, `--control`, `--node-id`; map text v1 and v2, read and written; the `node` and `placement` files; adoption of newer maps; IDs only in own slots; `E_MOVED`; the `CLUSTER` answer; what may join | map texts, good and damaged, through both engines with equal results; every refusal and exit; a kill at every write of the two files; `test_control`, `test_cluster_shards`, `test_space_n1`, `test_lease_witness`, `test_startup_errors`, `test_listen_exposure`, `test_empty_primary`, `test_refound_state`, `test_lab_witness_guard` |
| **B1. The link protocol** | hello, acknowledgement, the four frames, the instance number and its file, heartbeats, binding, SYNC and END, quarantine, steering; no transfers yet | the state machine in every order (below); a Rust node beside C++ nodes, through a forwarder that delays, cuts and freezes one direction; byte layouts of both engines compared |
| **B2. Transfers over links** | follow-ups that leave the node after their record is durable, resume when a link comes up, counted replies, the budget, pausing, a blocked primary that leaves and returns, a fenced one that withdraws | the cases of `test_xnode` and `test_cluster` as process tests; `test_xnode_proc`; money exact under kills and failovers |
| **C1. Moves** | the slot's record, all `MOVE` requests, staging in units, activation, proof, undo, follow-ups across moves with the rule of section 3 | the C++ driver moving slots from C++ to Rust, Rust to C++ and Rust to Rust; `test_lineage_move`, `test_s1`, `test_system_objects`, `test_index_wire`, `test_baseline_move`; the two tests of sections 3 and 4 |
| **C2. Failover and starts during a move** | the start barrier, sealing again, the role file with a cluster, `MOVE ROLE` during a promotion | `test_fail_closed`; `test_two_copy` `t10`; the crash matrix of `test_migrate` (67 cases) as a process test |
| **D. TLS and leftovers** | TLS on links, node names, kept connections to the witnesses, the remaining test hooks and gauges | the cluster cases of the three `test_port_auth` suites; `test_health_baseline`; every suite above over TLS; the four rows Stage 3 left for this stage |

**Order.** A, then B1, B2, C1, C2, D. C1 needs only A to start, so its slot record and staging can be written beside B1.

**Most of the work is tests.** About 6,400 lines of C++ tests (`test_xnode`, `test_cluster`, `test_migrate`,
`test_stage_chain`, `test_proof`) start engines inside the test program and cannot run on Rust. Their cases become process
tests that run on both engines. A case that needs a look inside becomes a Rust test and is named in its pull request. A
case that neither can show comes back by name. None is dropped silently.

**Links in every order (B1).** Two machines, one peer with two members, and between them connections that can be cut,
delayed or frozen in one direction. Either side may restart, be paused, or be replaced by its other member.

| Checked | Rule |
|---|---|
| Always | an open item is counted by its origin exactly once; no count goes below zero; a quarantined debt never grows |
| When bound | both sides named the same instance, and the count is exact after SYNC |
| On one member's connection | frames are handed on in the order they were sent, never from an older connection after a newer one |
| In the end | with both sides able to talk, every link binds again and every count returns to zero |

**Moves in every order (C1, C2).** A model of the witnesses' map, groups A and B with a synchronous pair each, a third
group C, one transfer from the moving slot and one to it, one client with a repeated request. Moves A to B, back to
A, and one that is undone. Steps: each driver step, done by one of two drivers; any answer lost; any node paused,
restarted or replaced by its standby; a map adopted late, or with one skipped; any link late.

| Checked | Rule |
|---|---|
| Always | no two groups serve the slot |
| Always | every confirmed write is in the group that serves the slot, or in the sealed copy it is taken from |
| Always | a transfer is credited at most once, and a request applied at most once for a client that follows section 4 |
| In the end | the move is done or undone, one group serves the slot, and every transfer is settled. Left out: a slot without proof, which waits for an operator |

Broken builds that must fail: activation on the epoch alone in placement v2; an export before the seal is durable; an
undo after an ordinary read; `E_MOVED` before the session is asked; a late copy of an older move accepted; objects missing
at the source left at the destination; the start barrier left out; a restarted instance that reuses its number; the owner
compared without the rule of section 3.

**Mixed clusters.** The wrapper of Stage 4 picks the engine per data directory: one Rust group among C++ groups, a Rust
primary with a C++ standby in every group, all Rust, and a node that changes engine at every start. The driver is
`snc_ctl` (C++), the witnesses are of either engine.

**From the reviews of the game workloads** (PR 930) **and Duet's six cases:**

| Case | Where |
|---|---|
| Two clients race on one revision, both repeat after a move (GW-02) | C1: one is applied, one gets the conflict, no change is lost |
| A lost answer, repeated at the old and at the new owner (GW-04) | C1, the table of section 4. The repeated answer has the status and the version, not the result's bytes |
| A busy slot moved under writes (GW-08) | C2: exact balances, never two owners; the longest pause between two accepted writes is reported for both engines, without a limit |
| The content after a move is the winner's | C1: count and digest, and every balance |
| A stale route | C1: the old owner refuses and applies nothing |
| A paused old owner | C2: it goes on only after its successor serves; nothing it had not made durable on two copies is ever confirmed |
| A copy older than a deletion (GW-10) | C1: an object deleted between the early copy and the seal is gone at the new owner |
| Expiry as an absolute time | Nothing that expires moves today. A type that wants it must store the time itself |

**Shared by all,** as in Stage 4: the behavior list, broken builds that each slice's tests must catch, the cases Duet
names run at volume, no skipped test.

**Merge rule, proposed.** As in Stage 4: green on both engines, and Codex and Duet at the exact head of every slice; no
tap from cody. A change to C++ is its own pull request with both reviews and cody's tap.

**Time (INF).** Stage 4 took about 26 hours from the go to its last merged code, with most of it waiting for checks and
reviews. This stage has fewer rows to build but more tests to rewrite: one to three days at the same pace.

## 7. Tools and client libraries

`snc_ctl` with its move driver (215 rows by the list's count), the C++ client libraries (47) and use of the engine inside
a C++ program (82) belong to no stage. They speak the same text and wire to either engine, and every test of this stage
uses them against Rust nodes, which shows that they work.

**Proposal: Stage 5 does not rewrite them, and nothing is exempted.** Whether they need a Rust version is decided with
RB-7, before Rust becomes the default. `flag.ctl.--cluster-name`, held for cody since Stage 4, goes with them.

## 8. Attempts to break this

| Attack | Result |
|---|---|
| Two Rust halves share a mistake | Each half meets C++ first; the forwarder and the frame layouts are checked against both |
| The link machine is right and its socket part is wrong | The process tests cut, freeze and delay real connections. The model does not replace them |
| A Rust node joins a cluster that runs with other link settings | Both engines refuse the link by name, as two C++ nodes do |
| A directory written by C++ in a cluster is started by Rust, or the other way round | Slot records, map, node, role and instance files have fixed bytes; format tests for each, and the mode that changes engine at every start |
| A Rust shard without room for a staged copy | C++ answers an error and the move goes on or is undone. Rust ends the process when memory is out (S1-3), which is a failover: C2 runs it |
| Staging in units lets a request slip in between | The slot is not served while staged, and each unit checks the map, the chain and the slot's change counter first, as in C++. A broken build without the check must fail |
| The rule of section 3 hides a second defect | The model runs with the rule and without it, and must find D-29 without it |
| Moving the default to placement v2 would close more | True (activation by the exact move). It changes a default of C++, so it is not proposed here |

**Not run and not claimed:** several machines, the R640, power loss with a cluster, more than one move at a time.

## 9. Questions

Codex and Duet: please answer yes, no or defer for each. *cody* marks what changes a contract, C++, or needs a go.

| # | Question | Recommendation |
|---|---|---|
| **S5-1** *cody* | Go for slices A, B1, B2, C1, C2 and D of section 6, under the merge rule there? | **Yes** |
| **S5-2** *cody* | Correct D-29 in C++ too, with the rule and the test of section 3, as its own pull request? | **Yes.** It makes money out of nothing, and the change is one condition |
| **S5-3** *cody* | Leave `snc_ctl`, the move driver and the C++ client libraries in C++ for this stage, exempt nothing, and decide with RB-7? | **Yes.** They already work with either engine |
| **S5-4** *cody* | Sessions stay behind when a slot moves; a repeat at the new owner is refused as in doubt (section 4)? | **Yes.** It is what both contracts say today, and it never applies twice |
| **S5-5** | Should both witnesses refuse a malformed or inconsistent map (AFR-G-39)? | **Defer** to a piece of its own after this stage: it changes both engines and needs its own cases |

## 10. Outside sources (EXT)

- Lee, Park, Kejriwal, Matsushita, Ousterhout,
  [Implementing Linearizability at Large Scale and Low Latency](https://web.eecs.umich.edu/~manosk/assets/papers/rifl.pdf)
  (RIFL, SOSP 2015), sections 3 and 4: "If the object migrates, then the completion record must move with it."
- [Kafka KIP-320](https://cwiki.apache.org/confluence/display/KAFKA/KIP-320:+Allow+fetchers+to+detect+and+handle+log+truncation):
  a request with an older epoch than the broker's is refused (`FENCED_LEADER_EPOCH`), one with a newer epoch is told to
  retry (`UNKNOWN_LEADER_EPOCH`). The epoch itself decides, not a comparison of old and new owner. SNC drops and holds in
  the same way.
- [Redis Cluster specification](https://redis.io/docs/latest/operate/oss_and_stack/reference/cluster-spec/): slots,
  `MOVED`, and the greater configuration epoch wins. Keys move one by one while both nodes answer for the slot, and
  confirmed writes can be lost in a failover. SNC seals the whole slot instead.
