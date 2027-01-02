# Rust Stage 5 result: clusters and slot moves

Status: **PROPOSED**, for Codex, Duet and then cody.
Plan: `RUST_BUILD_PLAN.md` section 4. Design: `RUST_STAGE5_DESIGN.md`. Labels: RUN, READ, INF.

## 1. What Rust does now

Several Rust pairs form one cluster. Each pair owns a part of the data, transfers cross from pair to pair, and a part moves
to another pair while both keep serving. **Each node and each witness may be C++ or Rust**, and a node can change engine at
any start. With this stage Rust does everything that the C++ server and witness do, except:

- `--pages` (huge pages), which decides only speed. Rust refuses it by name.
- The tools (`snc_ctl` with its move driver) and the C++ client libraries stay in C++ until RB-7 is decided (S5-3).

C++ stays the default engine (RB-7).

| Slice | Pull request |
|---|---|
| A the map | 939 |
| B1 links, B2 transfers over them | 943, 945 |
| C1 moves, C2 moves that meet a failover or a start | 946, 947 |
| D connections to the witnesses that stay, trace lines, `--report-ms` | 948 |
| Corrections in C++, by cody's yes | 937 (D-29: a transfer could be credited twice), 952 (D-30 and D-32, section 3) |

## 2. What was asked for

| Asked for in the design | State |
|---|---|
| The C++ test programs of a cluster (`test_xnode`, `test_cluster`, `test_migrate`, `test_stage_chain`, `test_proof`) as process tests on both engines | done but for the parts of section 2.1 that no server shows from outside |
| Every Python test that starts a server | passes on Rust, in plaintext and, for those of `ctest -L tls_suite`, over TLS. Not run: `test_xnode_proc.py x9` (needs an old build), `test_baseline_retry.py q1_blocked` (fails on C++ too) |
| Links in every order | `xnode/model.rs`, 1,000 random runs in the suite; a planted mistake is found |
| Moves in every order | `rust/tests/moves.rs`: three groups, two drivers and clients against a model |
| Failures during a move | `test_move_failover.py`, 66 cases with transfers running: C++ only, Rust only, and one cluster of both, either way round; Rust also over TLS |
| Nothing lost, nothing twice | every balance exact after random kills, freezes, moves and replaced primaries, Rust only and with each engine on either side |
| Longest pause of a busy slot that moves (GW-08), three runs each, one 4-CPU machine | Rust 78, 86 and 97 ms; C++ 86, 102 and 112 ms |
| No long turn in a shard while it serves (the reviews of C1), one million objects | longest step of a walk 121 µs (939 µs before), longest insert 0.8 ms (30.5 ms before); a lookup costs about 10 ns more |
| Broken builds are caught | C1 26 of 27, C2 11 of 12, D 8 of 8. The two others change nothing that is stored or answered. A 10, B1 9 and B2 16 of their 35, five of them (4 in A, 1 in B1) only since tests that came with PR 952: a map older or of another cluster that reaches a running server, one that another server kept meanwhile, a number with something after it, a link opened before its port |
| Behavior list, 516 rows of this stage | 414 `yes`, 69 `partial`, 33 `no`, judged with PR 952 and the two tests of this pull request, by reading the tests and both sources. `status.shard.create` moved here from Stage 4, whose 783 rows are now 634 `yes`: its new clause is about a shard without a slot. Section 7 has each open row and its reason |

Over TLS the tests that speak the byte protocol themselves cannot run on either engine, since they have no certificates.
What they check is below TLS, and the tests with real nodes on both ends run over it.

### 2.1 Where the cases of the C++ test programs are

They start engines inside the test program, so none can run on Rust. This is who checks the same thing on a real Rust
server, or on the Rust engine where a server does not show it. By reading, case by case.

| C++ | On Rust |
|---|---|
| `test_cluster` kill and restart, group failover | `test_xnode_proc.py` x6, x7; `test_move_failover.py` |
| `test_migrate`, every step and failure but one | `test_move_failover.py`, the same names, 66 of its 67 cases |
| `activated/driver/hint`: nobody tells the nodes of the new map, and a node that gets a follow-up sent under it asks at once | `test_node_link.py` `hinted`, on both engines: such a follow-up arrives, the server then asks many times faster than its one look a second, adopts the map, runs the follow-up, and goes back to one look. Without the rule the case fails on either engine. A whole move that only this rule finishes is not run: no server has a switch for its one look a second |
| `test_stage_chain` B A W M R | `moves.rs` `a_copy_is_made_in_turns_and_waits_for_the_disk`, `what_is_left_of_a_slot_goes_in_turns_too`; `test_s1.py` `off`, `crash` |
| I SU G | `moves.rs` `one_copy_at_a_time_and_a_newer_move_takes_over`; `test_s1.py` `duplicate`, `fence` |
| `test_proof` C D E | `test_cluster_map.py` `arrived`, `kept`; `moves.rs` `a_staged_slot_is_served_from_its_own_commit_on`; `test_fail_closed.py` |
| `test_xnode` X1 X2 X11 stalled and slow peers | `test_link_transfers.py` `budget`, `full` |
| X3 X4 X5 X14 X15 X16 X20 X24 X25 X27 X28 X29, cuts, one-way silence, restarts in every order | `xnode/model.rs`; in bytes `test_link_bytes.py` `bound`, `counts`, `runs`, `moved`, `silent` |
| X8 X12 X31, a slot that moves with transfers on the way, and what a replaced run had sent | `test_link_transfers.py` `foreign`, `late`, `retired`; `test_node_link.py` |
| X10 X23 accounting off, or off at one side | `test_link_bytes.py` `off` |
| X13 X21 X26 X22 X32, members that change or are not bound | `test_link_bytes.py` `runs`, `moved`, `let_go`, `silent` |
| X18 timers | `test_cluster_map.py` `words` |
| X19 X19b X34 X37, a blocked primary | `test_link_bytes.py` `waits`, `alone`, `let_go`, `bound` |
| X30 X35 X36, forged and early frames, the bytes of END | `test_link_bytes.py` `counts`, `bound` |
| X33 one user of a generation file | `test_xnode_proc.py` x33 |
| X38 a source that is gone | `test_transfer_room.py` `source`; `rust/tests/transfers.rs` |
| X17 churn | the 1,000 runs of `xnode/model.rs`; `test_move_failover.py` `busy` |

Not shown: the exact peak of queued items that X2 and X17 compute from the C++ engine's own counts, and X34's full send
queue at the very moment the block ends. The model covers the rule behind both, not a full queue.

## 3. Defects of C++ found in this stage

| | What C++ does | State |
|---|---|---|
| D-29 | credited a transfer twice if a node missed a placement epoch | corrected, PR 937 (AFR-R-67) |
| D-30 | a shard whose every slot went to other groups never ends once it is asked for a new ID, and all its clients hang | corrected, PR 952 (AFR-R-69) |
| D-32 | goes by a map it could not write, so that a start without the control plane takes an older one; a second start on a running server's directory can put an older map in place of its newer one; a `node` or `placement` file that cannot be read counts as none. Reproduced 3 of 3 with real servers | corrected, PR 952 (AFR-R-68) |

Rust does none of the three.

## 4. Differences that are left

| | C++ | Rust |
|---|---|---|
| D-31 | reads a map's UUID with something other than hex digits as another one | refuses such a map; no tool writes one |
| Link to a name that is slow to resolve | holds up the shard | a thread for each member dials |
| A peer that trickles a seed request or the answer to a start | each part has the whole time | 1 s and 2 s in all |
| `SNC_TRACE=1` | `admin_move_in` and `admin_move_out` with the time on the socket | without it |
| `intake_resume_restarts` | counts passes that start again | always 0, there is no such pass |

## 5. Limits

- **Not run and not claimed:** several machines, the R640, a power cut with a cluster, more than one move at a time, old
  and new builds together.
- The gaps of section 5 of the design stay, in both engines.

## 6. For Codex, Duet and cody

| # | Question | Recommendation |
|---|---|---|
| **S5-8** *cody* | Accept Stage 5 with the 102 open rows of section 7? | **Yes.** 33 are about things a Rust server cannot have (the C++ program interface, the C++ tools, statuses it never sends) or wait for S5-5. The 69 others are in Rust, but no test shows all of them. Most are numbers, words and counters. **Four are safety rules**: both shards have a new map before either sends its unsettled follow-ups again (`guarantee.AFR-G-38`), every connection checks who the other side is (`guarantee.AFR-G-64`, shown for the links), a fenced node stops running follow-ups itself (`contract.shard.withdraw.links-closed`), and a seal that waits for a silent standby ends right (`contract.engine.wait-lsn.withdrawn`). They stay open and get their tests before any switch under RB-7 |
| **S5-9** *cody* | What comes next: the preparation of RB-7 (may Rust become the default?) | **Yes**, as a plan first: what has to be shown before Rust may be the default (the tests of the four safety rules of S5-8 among it), which runs on the R640 that takes, and what becomes of the tools and client libraries that are C++ today. No switch and no R640 run without a further yes |

## 7. The 102 open rows

Partial means: Rust has it, but no test shows all of it, or it differs in a detail named here.

### 7.1 No (33)

| Rows | Why | Which |
|---|---|---|
| 12 | Only the in-process C++ API can reach it, or it cannot happen; Rust has nothing like it | `default.snc.timeout_s`, `refuse.cluster.cluster-a-group-with-no-members-9068`, `refuse.cluster.cluster-a-group-with-no-shards-a9d9`, `refuse.cluster.cluster-a-slot-assigned-to-no-adfd`, `refuse.engine.cluster-cluster-arrived-needs-every-slot-f4ab`, `refuse.engine.cluster-cluster-slots-needs-every-slot-5f02`, `refuse.engine.cluster-group-id-or-member-out-48f5`, `refuse.shard.snc-out-of-memory-for-a-dab2`, `refuse.shard.snc-shard-a-counted-reply-returned-db9f`, `refuse.shard.snc-shard-exchange-budget-must-be-46ae`, `refuse.shard.snc-shard-exchanges-ended-exceed-started-02d1`, `refuse.shard.snc-shard-follow-up-exchange-of-bf2b` |
| 7 | The command line tool and the move driver stay C++ (decided with RB-7), so Rust's server has no such text | `refuse.placement.placement-unknown-or-repeated-node-b47c`, `refuse.placement.placement-v1-cannot-carry-arrivals-8b81`, `reply.control.no-no-control-member-answered-9c86`, `reply.migrate.no-no-control-member-answered-9c86`, `text.control.ok-no-already-0f85`, `text.control.placement-init-b5b8`, `text.migrate.placement-cas-e4f2` |
| 6 | Rust has no such status (C++ itself never sends the wrong-node one) | `enum.types.Status.E_SHUTTING_DOWN`, `enum.types.Status.E_WRONG_NODE`, `text.object_id.e-no-memory-2f17`, `text.object_id.e-shutting-down-435d`, `text.object_id.e-unknown-status-2ac4`, `text.object_id.e-wrong-node-0d93` |
| 4 | Inner C++ detail without a counterpart in Rust | `const.slot_state.kSlotStateCreateOp`, `const.slot_state.kSlotStateIndexId`, `text.slot_state.system-slotstate-create-80ec`, `text.slot_state.system-slotstate-slot-2a01` |
| 2 | The test server's own line in C++ (kept connections of the real server are shown by test_server_cli) | `text.migrate.ok-keep-5577`, `verb.migrate.KEEP-1` |
| 1 | C++ only: a switch for tests in the same process | `config.links_generation_test` |
| 1 | Stays open on purpose: the witness does not check a whole map yet (S5-5, put off in the plan) | `guarantee.AFR-G-39` |

### 7.2 Partial (69)

| Rows | Why | Which |
|---|---|---|
| 13 | A number that is only read in both sources, or that a test would also accept with another value | `config.link_hold_max`, `config.move_unit_bytes`, `config.move_unit_us`, `config.move_window_bytes`, `config.placement_poll_ms`, `const.ha.kHandshakeMs`, `const.ha.kIdleMs`, `const.ha.kRetryMs`, `const.node_link.kConnectTimeoutNs`, `const.node_link.kOutCap`, `const.node_link.kRetryNs`, `time.control.resolve`, `time.engine.watch_placement` |
| 13 | One of its statuses is not seen in a test (E_STANDBY, or the one Rust does not have: E_SHUTTING_DOWN, E_NO_MEMORY, E_WRONG_NODE) | `status.engine.export_slot`, `status.engine.seal_slot`, `status.engine.slot_objects`, `status.engine.stage_slot`, `status.engine.unseal_slot`, `status.object_id.status_name`, `status.shard.emit_result`, `status.shard.export_slot`, `status.shard.reseal_slot`, `status.shard.seal_slot`, `status.shard.stage_admit`, `status.shard.stage_unit`, `status.shard.unseal_slot` |
| 12 | Shown, or compared with 0 only: no test makes it count | `gauge.intake_resume_coalesced`, `gauge.intake_resume_owed`, `gauge.intake_resume_restarts`, `gauge.xnode_debt_increases`, `gauge.xnode_drops_to_resume`, `gauge.xnode_handoff_drops`, `gauge.xnode_held_for_peers`, `gauge.xnode_held_underflow`, `gauge.xnode_reply_drops`, `gauge.xnode_stale_tags`, `gauge.xnode_tag_drops`, `gauge.xnode_uncounted` |
| 10 | The name or the text is in Rust, but no test compares it | `reply.control.-2e42`, `reply.control.node-b081`, `text.ha.move-have-6249`, `text.ha.move-info-b433`, `text.ha.no-bad-request-no-unknown-request-0808`, `text.ha.read-0a37`, `text.ha.to-port-f45d`, `text.node_link.held-for-49c5`, `text.node_link.plaintext-mode-dials-loopback-only-5864`, `text.placement.node-b081` |
| 1 | That a node asks at once is shown (test_node_link.py `hinted`), the 50 ms between two such looks are only read | `contract.engine.map.hint-refresh` |
| 5 | The tests compare only part of the text | `exit.server.2.snc-server-names-this-node-group-8fa3`, `refuse.engine.start-barrier-this-data-directory-has-1822`, `refuse.shard.snc-shard-slot-not-re-sealed-363f`, `refuse.snc_server.snc-server-names-this-node-group-8fa3`, `reply.migrate.no-the-witnesses-have-not-recorded-4ce3` |
| 2 | A small test is missing: with TLS, one member name given twice in --control and in --cluster | `contract.control.members.name-once`, `reply.control.the-member-name-is-given-twice-5a9a` |
| 2 | A small test is missing: with TLS, a placement map whose nodes have no names | `exit.server.2.control-the-placement-map-s-admin-260b`, `refuse.snc_server.control-the-placement-map-s-admin-260b` |
| 1 | The order and the malformed map are shown; the 2 s for each member are only read in both sources | `contract.control.get.first-answer` |
| 1 | A small test is missing: a seal or stage that waits for a standby which never answers: E_FENCED after a takeover, E_OVERLOADED after 10 s (test_s1.py fence takes E_STANDBY too) | `contract.engine.wait-lsn.withdrawn` |
| 1 | The word comes within a few seconds; no test bounds "at once" (a heartbeat comes every 100 ms anyway) | `contract.node_link.heartbeat` |
| 1 | Partly shown: the connection that is not seen is reset; no test has a peer that stops reading for T_dead | `contract.node_link.stuck-output` |
| 1 | Shown from outside for the links; that the fenced node stops running follow-ups itself is not looked at | `contract.shard.withdraw.links-closed` |
| 1 | Its refusals are shown, but no test gives it a right value whose effect is seen | `flag.server.--move-window-bytes` |
| 1 | A small test is missing: the order itself, with two shards: both have the new map before either sends its unsettled follow-ups again | `guarantee.AFR-G-38` |
| 1 | A move and a restored member are shown; that every kind of connection checks the member's identity needs TLS and is shown for the links only | `guarantee.AFR-G-64` |
| 1 | Follow-up intake: the text is there, the case is not tested (kept from Stage 3) | `refuse.engine.follow-up-intake-exchange-budget-must-87ed` |
| 1 | Shown at one of its two places (the lock file), not at the file itself | `refuse.links_generation.links-generation-cannot-open-c625` |
| 1 | Each status is shown, but not E_STALE on a shard without a slot | `status.shard.create` |
