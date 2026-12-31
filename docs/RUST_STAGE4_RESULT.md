# Rust Stage 4 result: two nodes as a pair

Status: **ACCEPTED** by cody on 2026-12-31, after both reviewers (`handoff/RUST_Build_Owner_Decision.md`).
Plan: `RUST_BUILD_PLAN.md` section 4. Design: `RUST_STAGE4_DESIGN.md`. Labels: RUN, READ, INF.

## 1. What a Rust pair does now

Two Rust servers do what a C++ pair does: one serves, the other holds a full copy and takes over. With witnesses, or in a
synchronous pair with `--replica-timeout-ms 0`, the OK for a durable write stands for two copies. A pair without witnesses
may be told by flag to go on alone after a timeout, or not to wait for the standby at all (`--async-replica`). Both need
`--accept-acked-write-loss`. It then confirms durable writes with one copy, and a takeover can lose them (section 5). A new node is seeded from the other one, a returned node starts only as what the witnesses say it is, and
every port can use TLS. **The two nodes, and the witnesses, may each be C++ or Rust**, and a node can change engine at any
start.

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
| Every behavior of the list has a test on both engines, or an exemption | 598 of 805 rows, and 37 more with this pull request. The 170 others are named in section 3, for S4-6 |
| Nothing acknowledged is lost in a takeover | for durable writes of a synchronous pair whose primary never goes on alone (`--replica-timeout-ms 0`, no witnesses, promoted by `PROMOTE`): 210 takeovers under transfers and numbered deposits, 101 of them cut short once by a kill: every balance exact (`takeover.rs`, 70 rounds each with Rust first, C++ first, and nodes that change engine at every start) |
| Never two nodes that serve | the witness talk in every order against a model: 11 million states, each of eight rules shown to be needed (PR 910) |
| Seeding cut at any step | the new node killed at every step, both engines as source and target (PR 905) |
| `dm-log-writes` repeated | green in CI at each head |
| Broken builds are caught | 408 planted, 357 caught, section 2.1 |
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
| this one | 12 of 12 | |

Each is named in its pull request.

## 3. The behavior list, 805 rows

`rust/parity/behaviors.tsv` as judged in PR 926: of 805 rows tagged Stage 4, **598 `yes`, 170 `partial`, 37 `no`**. This
pull request adds tests for **37** of the open rows (3.1). **21** belong to Stage 5 (3.2). The other **149** are in 3.3.
With them the list has 635 `yes`, 133 `partial` and 37 `no`; it is changed after this pull request is merged.

### 3.1 37 rows that get their test here

Each runs on both servers. The first seven are about safety: a promotion waits for the log and for its new term and lease
block on the disk, a
new term, a promotion, a checkpoint and a stop take turns, a refused Hello changes no term, STATUS shows no proof beside
another term, and a primary counts its leave from when it asked (`test_standby_link.py` settles, turns, late, one_term, for
C++ also `test_standby_term.cpp`; `test_witness_talk.py` lapsed). The others are refusals and
answers, compared word for word (`test_tls_edges.py` flags and elsewhere, `test_promote_guard.py` g1, g7 and g18,
`test_starts.py`, `test_seed_link.py`, `test_witness_talk.py` unheard). They showed one wrong word: after a promotion Rust
logged "this primary started" where C++ says "this primary was promoted". Corrected.

`contract.engine.adopt.takes-turns`, `contract.engine.promote.settles-log`,
`contract.engine.promote.term-durable-first`, `contract.engine.status.proven-one-term`,
`contract.engine.stop.adoption`, `contract.replication.admit.newer-term`, `contract.replication.authority-from-ping`,
`contract.snc_server.promote.request-form`, `exit.server.2.snc-server-in-tls-mode-replica-f901`,
`exit.server.2.snc-server-rejoin-2cae`, `exit.server.2.snc-server-standby-host-is-not-7c97`,
`exit.witness.2.snc-witness-in-tls-mode-every-fc21`, `exit.witness.2.snc-witness-peers-names-this-witness-2961`,
`exit.witness.2.snc-witness-tls-dir-and-cluster-3a97`, `refuse.snc_server.snc-server-in-tls-mode-replica-f901`,
`refuse.snc_server.snc-server-rejoin-2cae`, `refuse.snc_server.snc-server-standby-host-is-not-7c97`,
`refuse.snc_witness.snc-witness-in-tls-mode-every-fc21`,
`refuse.snc_witness.snc-witness-peers-names-this-witness-2961`,
`refuse.snc_witness.snc-witness-tls-dir-and-cluster-3a97`, `exit.server.2.snc-server-binding-needs-tls-dir-619a`,
`exit.server.2.snc-server-on-another-machine-but-d0eb`, `exit.server.2.snc-server-replica-of-without-witness-2e9f`,
`exit.server.2.snc-server-tls-dir-and-cluster-83aa`, `refuse.snc_server.snc-server-binding-needs-tls-dir-619a`,
`refuse.snc_server.snc-server-on-another-machine-but-d0eb`,
`refuse.snc_server.snc-server-replica-of-without-witness-2e9f`,
`refuse.snc_server.snc-server-tls-dir-and-cluster-83aa`, `reply.snc_server.no-promote-term-uuid-or-promote-5a6f`,
`reply.snc_server.no-term-is-not-this-node-01a9`, `reply.snc_server.no-unproven-no-primary-of-this-a026`,
`reply.snc_server.the-witnesses-disagree-on-this-group-991a`,
`refuse.engine.a-superblock-appeared-after-the-restart-7ebf`, `refuse.seed.seed-is-not-loopback-and-without-4e91`,
`print.snc_server.promote-force-promoting-to-term-without-bcc7`,
`print.snc_server.witness-recorded-not-ready-at-v-d20c`, `print.snc_server.witness-this-primary-is-not-on-532b`

### 3.2 21 rows that move to Stage 5

They are about clusters and slot moves, which Rust still refuses by name.

`const.ha.kHandshakeMs`, `const.ha.kIdleMs`, `const.ha.kRetryMs`, `env.SNC_HA_KEEP`, `text.ha.handshake-7cc6`,
`text.ha.keep-1-d82a`, `text.ha.kept-1e61`, `text.ha.no-bad-request-no-unknown-request-0808`, `text.ha.ok-keep-5577`,
`text.ha.read-0a37`, `text.ha.to-port-f45d`, `enum.tls.Chan.LINK`, `exit.server.2.snc-server-in-tls-mode-every-3303`,
`refuse.engine.promote-no-linearizable-placement-read-start-3115`,
`refuse.engine.start-barrier-the-control-plane-stopped-50c2`,
`refuse.engine.start-barrier-this-data-directory-has-1822`, `refuse.snc_server.adopt-role-primary-a-member-of-9e42`,
`refuse.snc_server.adopt-role-primary-the-control-plane-d272`,
`refuse.snc_server.adopt-role-primary-this-data-directory-aa69`,
`refuse.snc_server.snc-server-in-tls-mode-every-3303`, `text.tls.snc-link-1-dbe7`

### 3.3 The other 149 rows, for S4-6

Rust has these, except the inner details and the guarantees. No test on both servers shows all of them. I propose to accept
them as they are.

**16. Guarantees that C++ does not give either, or that need more than this stage. They stay open in `SNC_GUARANTEES.md`.**

`guarantee.AFR-G-32`, `guarantee.AFR-G-34`, `guarantee.AFR-G-40`, `guarantee.AFR-G-41`, `guarantee.AFR-G-43`,
`guarantee.AFR-G-63`, `guarantee.AFR-G-04`, `guarantee.AFR-G-12`, `guarantee.AFR-G-30`, `guarantee.AFR-G-31`,
`guarantee.AFR-G-33`, `guarantee.AFR-G-35`, `guarantee.AFR-G-36`, `guarantee.AFR-G-48`, `guarantee.AFR-G-55`,
`guarantee.AFR-G-58`

**11. Inner details of C++, or places that cannot be reached: only a program with the C++ library causes it, or an earlier check refuses with a text that is shown.**

`refuse.tls.eventfd-c25c`, `text.paxos.unnamed-machine-lines-and-no-legacy-fb0d`,
`text.tls.no-verified-peer-chain-cf5a`, `text.tls.out-of-memory-6bf5`, `text.tls.proc-self-task-838f`,
`text.tls.providers-268d`, `fatal.engine.seed-superblock-not-readable-after-seeding-f612`,
`refuse.engine.promote-not-a-running-standby-89dd`, `refuse.replication.snc-standby-cannot-listen-on-8891`,
`exit.witness.2.snc-witness-peers-b252`, `refuse.snc_witness.snc-witness-peers-b252`

**46. A time, a size or a default that is only read in both sources, or that a test would accept with a nearby value.**

`default.ha.backlog`, `default.paxos.deadline_ms`, `default.replication.retain_bytes`,
`default.server.standby_host_given`, `default.snc_server.timeout_ms`, `default.tls.timeout`,
`default.witness.failover_ms`, `default.witness.poll_ms`, `default.witness.port`, `default.witness.pport`,
`default.witness.sport`, `flag.witness.--poll-ms`, `time.engine.promote`, `time.engine.start_`, `time.ha.keep_until`,
`time.replication.start_disk`, `time.snc_server.main`, `time.snc_witness.main`, `time.snc_witness.watch`,
`time.tls.init`, `time.tls.log_refusal`, `const.snc_witness.kKeepIdleMs`, `const.snc_witness.kKeptPerPeer`,
`contract.snc_witness.kept-per-peer`, `config.restart_probe_ms`, `const.replication.kDiskFrame`,
`const.replication.kDiskQueued`, `const.replication.kLeaseNs`, `const.replication.kReceiveBuffer`,
`contract.engine.ckpt.log-kept-for-standby`, `contract.replication.catchup-readahead-bound`,
`contract.replication.grant-per-ping`, `contract.seed.serve.pins`, `contract.snc_server.ckpt.own-thread`,
`contract.snc_server.main-loop-tick`, `contract.snc_witness.health.fallback`,
`contract.snc_witness.suspect.full-timeout`, `contract.tls.expiry-warning`, `field.snc_server.RESOURCES.degraded`,
`field.snc_server.RESOURCES.disk_queued`, `field.snc_server.RESOURCES.disk_queued_hwm`,
`flag.server.--replica-retain-mib`, `time.seed.serve_seed`, `config.replica_retain_bytes`,
`config.replica_retain_disk_bytes`, `const.replication.kReceiveTurn`

**56. Words of a printed line, a log reason or a thread name that no test compares in full.**

`print.snc_witness.snc-witness-group-state-version-term-307d`,
`print.snc_witness.snc-witness-listening-on-host-loopback-3b7e`,
`print.snc_witness.snc-witness-liveness-polled-with-health-c2cc`,
`print.snc_witness.snc-witness-no-pair-to-watch-3c91`, `print.snc_witness.snc-witness-port-witness-es-e271`,
`print.snc_witness.snc-witness-tls-as-in-cluster-c98e`, `print.snc_witness.t-group-failover-learned-node-serves-7b90`,
`print.snc_witness.t-group-failover-primary-silent-for-3db7`,
`print.snc_witness.t-group-node-answers-health-polled-c1bd`, `print.snc_witness.t-group-node-does-not-know-c2c8`,
`print.snc_witness.t-group-primary-term-degrade-continues-7371`, `print.snc_witness.t-group-primary-up-term-3b5b`,
`print.snc_witness.t-group-primary-up-term-learned-7be4`, `text.snc_witness.127-0-0-1-0-0-d6be`,
`text.snc_witness.role-p-role-n-t-group-8b97`, `text.snc_witness.role-p-role-n-uuid-term-f63d`,
`text.snc_witness.witness-4a86`, `text.ha.no-tls-channel-configured-for-port-e77c`,
`text.replication.handshake-deadline-0863`, `text.replication.plaintext-mode-dials-loopback-only-5864`,
`text.tls.cluster-not-8836`, `text.tls.connection-closed-8317`, `text.tls.dropped-ad3f`,
`text.tls.dropped-handshake-deadline-808e`, `text.tls.handshake-deadline-0863`, `text.tls.may-not-use-this-port-523d`,
`text.tls.no-alpn-d841`, `text.tls.not-557f`, `text.tls.snc-tls-5018`, `text.tls.snc-tls-expiry-a514`,
`text.tls.the-peer-certificate-a-certificate-in-4550`, `text.tls.the-server-is-not-27c5`,
`text.tls.the-server-is-not-a-member-a9cb`, `reply.snc_server.no-unknown-request-e8df`,
`reply.snc_witness.no-bad-request-e817`, `reply.snc_witness.no-term-is-left-after-this-4c25`,
`reply.snc_witness.the-primary-runs-without-its-standby-de4c`,
`reply.snc_witness.the-standby-is-not-the-primary-d577`, `text.snc_server.no-unknown-request-e8df`,
`refuse.ha.snc-kept-connection-closed-e502`, `reply.ha.age-cap-1744`, `reply.ha.peer-chain-invalid-2af3`,
`text.snc_witness.on-the-witness-port-346d`, `reply.snc_server.term-is-not-this-node-s-24c1`,
`reply.snc_server.the-record-names-another-primary-4298`, `reply.snc_server.unproven-no-primary-of-this-term-0b6e`,
`exit.witness.2.usage-snc-witness-port-p-primary-dbe2`, `refuse.snc_witness.usage-snc-witness-port-p-primary-dbe2`,
`print.snc_server.snc-server-listening-on-host-loopback-4617`,
`print.snc_server.tls-as-certificate-valid-more-days-1a6f`, `text.conn_set.client-d2a0`, `text.seed.seed-9271`,
`print.snc_server.replicating-to-sync-async-c61d`, `print.snc_server.witness-this-primary-s-term-was-03a3`,
`text.snc_server.promote-aa87`, `text.snc_server.none-22d4`

**19. One step or one order that no test forces.** Both sources do the same (READ).

| Row | What no test shows |
|---|---|
| `exit.server.1.rejoin-cannot-move-the-data-directory-8d0f`, `fatal.engine.cannot-rename-03b1`, `fatal.engine.cannot-write-24a9`, `text.snc_server.rejoin-cannot-move-the-data-directory-8d0f` | in Rust, but no test makes the step fail |
| `config.seed_from_name`, `refuse.seed.seed-tls-to-9d5f` | no test offers a seed server with another name |
| `contract.paxos.no-quorum`, `contract.paxos.self-serialised` | no test holds the proposal lock |
| `contract.admin_loop.strict-kept-lines` | the server's part is shown, the witness's is not |
| `contract.engine.promote.checks-before-change` | authority and lease block are shown; the placement is Stage 5 |
| `contract.engine.start.role-written-late` | the order with the first superblock of a new directory is not shown |
| `contract.engine.start.standby-ports-before-write` | the first sentence is shown, that a seed writes before it takes the ports is not |
| `contract.seed.serve.no-checkpoint` | no server without a checkpoint was asked |
| `contract.shard.authority.before-load` | no test has a full backlog when the leave ends |
| `contract.shard.check-order.authority-first` | E_STALE first is shown; the cases with a full budget, ring or memory are not |
| `contract.snc_server.start.empty-primary` | the part with --control is Stage 5 |
| `contract.snc_server.witness.not-ready-at-start` | that it comes before READY after a promotion is not compared |
| `contract.snc_server.witness.recorded-first` | the first record and a restart are shown, a promotion is not |
| `signal.witness.SIGPIPE` | only read; Rust ignores it from the start |

**1. Held for cody:** `flag.ctl.--cluster-name`. Whether there is a Rust `snc_ctl` is a question for Stage 5.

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
| **S4-6** *cody* | Accept Stage 4 with the open rows of section 3? | **Yes.** An open guarantee stays open in `SNC_GUARANTEES.md`. 21 rows wait for Stage 5. The other 149 are times, sizes, words of log lines, guarantees C++ does not give either, and 19 single steps that both sources do alike |
| **S4-7** *cody* | Go for the design of Stage 5 (clusters and slot moves)? Design only | **Yes.** No code starts before the design is reviewed and accepted |

**R640.** One visit for Stages 1 to 4 together is still my recommendation. It blocks no code and is not part of these
questions.
