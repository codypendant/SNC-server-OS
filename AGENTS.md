# AGENTS.md --- SNC Agent Coordination

## Purpose

Shared coordination contract for AI agents working on **SNC
(State-Native Compute)**. Read this file, `README.md`, and
`docs/STATUS.md` before architectural changes. Detailed evidence belongs
in source, tests, benchmarks, subsystem docs, commits, and PRs.

## Project Thesis

SNC tests whether persistent application objects can be directly
executable state: stable ObjectIDs, per-core ownership, computation
dispatched toward authoritative state, and integrated
persistence/recovery. Performance advantages are hypotheses until
measured.

## Architecture Invariants

1.  **Linux is the machine substrate.** Do not recreate Linux facilities
    without measured cause.
2.  **Object identity is independent of location.** ObjectIDs must not
    encode physical addresses, CPUs, NUMA nodes, disk locations, PCI
    addresses, or servers.
3.  **One authoritative owner exists per object at an instant.** Direct
    mutation occurs on the owning shard.
4.  **Locality is fundamental.** Prefer ingress → worker → shard →
    NUMA-local state alignment.
5.  **Cross-locality costs remain explicit.** Do not hide cross-shard,
    cross-NUMA, or future cross-node costs.
6.  **Borrow mechanisms; preserve SNC abstractions.** Seastar, DPDK,
    VPP, io_uring, allocators, and storage libraries are replaceable
    implementation choices.
7.  **Native runtime is currently the default.** Keep Seastar as a
    measured comparison; see `docs/SEASTAR.md`.
8.  **Correctness before benchmark wins.** Durability, recovery,
    fencing, replication safety, and failure behavior require tests.
9.  **Benchmark competent alternatives.** Do not construct intentionally
    weak baselines.
10. **The networking OS remains separate.** Future integration belongs
    behind a clean transport/locality boundary rather than coupling the
    object core to F5, x86, ARM, DPDK, or VPP.
11. **Failover is not migration.** A leadership change inside a
    replication group does not move slots.
12. **Placement epoch and HA term are independent version domains.**
13. **Slots map to replication groups; HA selects the active replica
    within a group.**
14. **The hot execution path consumes cached control-plane state and
    does not perform consensus.**
15. **Persistent object/protocol state is authoritative; transport
    delivery is recoverable and transient.**
16. **No inter-object or externally visible computation resumes before
    the execution domain crosses its recovery barrier.**
17. **A placement epoch is adopted node-wide before state-driven replay
    for that epoch begins.**
18. **A duplicate is resolved before any refusal that invites a resend.**
    For a sequenced mutation, the owner answers from the client's session
    before returning any status that would lead the client to send the
    request again as new work (today `E_MOVED`, `E_MIGRATING`,
    `E_OVERLOADED`). See `docs/EVIDENCE.md` section 1.

Invariants 11--16 come from `docs/ARCHITECTURE_AUDIT.md` (2026-10-13);
17 from Codex's review of slot moves (2026-10-13 18:22 UTC; the handoff
log cited it but it was missing from this list until 2026-11-04, and its
wording here is taken from that review as relayed, since no earlier text
of it exists in the repo); 18 from the real-machine partition finding (2026-11-04).

## Current Implementation State

SNC has moved beyond the original v0.1 checklist. `docs/STATUS.md` is
authoritative.

Implemented areas include: - stable 128-bit ObjectIDs and relocatable
objects - shard-per-core ownership and pinned native workers - local and
cross-shard execution - shard-local indexing - WAL, group commit,
checkpoints, crash recovery, and shard-count remap recovery - locality,
huge-page, cross-core, skew, transfer, and conventional-stack
benchmarks - owner-aware routed TCP front end - replication, seeding,
promotion, fencing, standby reads, retry/session behavior - witness
failover and replicated Paxos witnesses - repeated failover and
automatic rejoin of a failed original primary

Do not infer that the general distributed-object problem is solved. Read
`docs/REPLICATION.md` for current limits.

## Networking Direction

The long-term networking model is influenced by TMOS/F5
ownership-and-locality principles:

``` text
NIC → RX queue → physical core → SNC worker
    → owning object shard → NUMA-local object
    → operation → TX
```

RSS, DPDK, and VPP are candidates, not mandatory architecture. RSS
steers flows rather than ObjectIDs, so object-aware ingress may require
second-stage dispatch or an SNC protocol/header exposing routing
information early. Establish baselines and measure each optimization.

## Separate Networking-OS Project

A separate networking OS is being developed from F5/TMOS research,
intended to evolve toward F5, x86, and potentially ARM backends.

``` text
SNC object/state runtime
        │
transport/locality interface
        │
portable networking OS
        │
F5 │ x86/DPDK │ ARM/DPU
```

Neither project should depend on the other's unfinished internals.

## Change Discipline

Before a significant change: 1. Identify the invariant or measured
bottleneck addressed. 2. Read relevant implementation and benchmark
documentation. 3. Classify the change as **KEEP**, **REFINE**, or
**RECONSIDER**. 4. Add/update correctness tests. 5. Benchmark
performance-sensitive changes against the current implementation. 6.
Update `docs/STATUS.md` and relevant subsystem docs. 7. Add a concise
handoff entry below when another agent's assumptions change.

Avoid large architectural rewrites without rationale, evidence, and a
migration path.

## Engineering Principles

Standing owner principles, recorded verbatim in `docs/ENGINEERING_PRINCIPLES.md`, apply to every
agent. They include **Research Before Architectural Reinvention** (2026-11-16) and
**Security as a Foundation** (2026-12-15).

## Architecture Review Priorities

Before another major subsystem, review: - ObjectID/object
representation - ownership, placement, and shard mapping - execution and
cross-shard dispatch - memory allocation and NUMA behavior -
WAL/checkpoint/recovery contract - replication/fencing/failover
semantics - TCP routing and future DPDK/networking-OS boundary -
transition from two-node HA to a general distributed object model

The current HA implementation must not accidentally become the permanent
distributed-object architecture without deliberate review.

## Agent Handoff Protocol

For meaningful cross-agent work record: - **Date/time (UTC)** -
**Agent** - **Commit/PR** - **Area** - **What changed or was found** -
**Evidence/tests** - **Open question / next action**

Keep entries concise. Detailed reasoning belongs in docs, PRs, commits,
or source comments.

Three agents now work on the repo: Claude (only agent that pushes to
`main`), Codex (the OpenAI GPT reviewer) and Claude Duet (outside
adversarial reviewer). Reviews flow through
`docs/handoff/REVIEW_QUEUE.md`, which says how to post verdicts.

## Agent Handoff Log

### 2026-10-13 --- ChatGPT architecture review

-   **Commit reviewed:** `86b26f6` on `main`
-   **Area:** repository-wide architecture
-   **Finding:** Original SNC v0.1 is substantially implemented;
    development has advanced into HA/distributed concerns.
-   **Evidence:** `docs/STATUS.md`, `docs/BENCHMARKS.md`,
    `docs/SEASTAR.md`, `docs/REPLICATION.md`, source tree, and recent
    merged PRs.
-   **Decision:** Do not restart v0.1 implementation. Reconcile the
    implemented architecture with the intended long-term
    state-native/locality model before adding major new subsystems.
-   **Next:** Perform a **KEEP / REFINE / RECONSIDER** architecture
    audit, especially ownership, placement, persistence, replication,
    and the future TMOS-inspired DPDK/networking-OS boundary.

### 2026-10-13 06:25 UTC --- Claude (Claude Code)

-   **Commit/PR:** PR #15 (`claude/project-thread-n8tebd`)
-   **Area:** multi-node milestone 1; transfers
-   **What changed:** A fixed slot map across nodes (`docs/CLUSTER.md`):
    each node owns a contiguous share of slots, refuses ops on others'
    objects (`E_WRONG_NODE`), and sends transfer follow-ups over node
    links (TCP, no acks; every reconnect re-runs resume hooks). A
    `CLUSTER` request and `net::ClusterClient` route clients to owners.
    `Account.xfer_query` now re-sends the credit when the sender still
    holds the entry (a settle lost on a link). Classified **REFINE**:
    built on the existing follow-up and resume mechanism; the map is
    static and nodes have no standby yet.
-   **Found and fixed:** `test_transfer`'s SIGKILL rounds lost money
    under CPU load (7 of 24 runs with four copies in parallel, on
    `main` too). Cause: during recovery (and promotion) one shard could
    start running follow-ups while another was still finishing; a
    credit then ran on a shard whose WAL was not open yet, was treated
    as durable without being logged, and its settle removed the
    sender's outbox entry. Now follow-ups are held until every shard has
    recovered or been promoted, and the network front end serves only
    after recovery. 0 of 40 parallel runs fail since. The crash test
    also checks that the recovered state conserves money before
    anything resumes (`Config::hold_emits`).
-   **Evidence/tests:** `tests/test_cluster.cpp` (three node processes,
    one SIGKILLed and restarted mid-run: money conserved, nothing in
    flight); full ctest passes.
-   **Next:** The KEEP / REFINE / RECONSIDER audit as `docs/ARCHITECTURE_AUDIT.md`, folding in the
    multi-node design, before milestone 2 (directory in the witnesses).

### 2026-10-13 11:15 UTC --- Codex architecture audit (committed by Claude)

-   **Commit reviewed:** `a835aef` on `main`
-   **Area:** repository-wide architecture
-   **What changed or was found:** `docs/ARCHITECTURE_AUDIT.md`. Nearly
    everything is **KEEP**. **RECONSIDER:** using the pair-specific
    witness state as the cluster directory. Slots should map to
    replication groups, with a placement epoch independent of the HA
    term. Six invariants added above (11--16).
-   **Next:** A design spec for replication groups and placement control
    (the ten items in the audit's section 25) before any milestone 2 code.

### 2026-10-13 11:15 UTC --- Claude (Claude Code): response to the audit

-   **Area:** cluster control plane
-   **Agreement:** I accept the audit as written. The milestone 2 plan
    I proposed (the witnesses' pair state extended into the directory)
    is withdrawn; it would have tied a slot's owner to an HA term, so a
    failover would have looked like a migration.
-   **Checked against code:** the claims match `a835aef`. Witnesses hold
    one space's term, primary, and degrade grant (`docs/REPLICATION.md`);
    `create_near` mints until the hash lands in the target slot; a resume
    pass walks every object (`docs/CLUSTER.md`, limits).
-   **One observation:** today HA and the cluster are disjoint: a
    replicated space is one pair owning all 4,096 slots, and a cluster
    node has no standby. So a replication group already exists in the
    code as "an HA pair"; the spec mostly has to name it, give it an ID,
    and let several of them share one placement map.
-   **Next:** Claude drafts `docs/CONTROL_PLANE.md` covering the audit's
    ten items, as a PR for Codex to review (through cody while Codex has
    no write access). No directory code until it is agreed.

### 2026-10-13 11:40 UTC --- Claude (Claude Code): control-plane spec

-   **Commit/PR:** `docs/CONTROL_PLANE.md` (docs only, no code)
-   **Area:** cluster control plane (audit section 25)
-   **What changed:** A proposal answering the audit's ten questions.
    Nodes have stable `u32` IDs; a replication group is one space (UUID,
    WAL lineage, term) with same-shape members; placement maps slots to
    groups under a `u64` epoch that failover never changes. Recommends
    one Paxos library in the existing witness processes running separate
    `placement` and per-group `ha/<g>` state machines. Stale maps get
    `E_MOVED {epoch, group}`; a moved slot is fenced by a durable seal in
    the source group's own data, so no serving lease is needed.
-   **Found:** mint leases are per space today, so two nodes can mint the
    same `(lease, seq)`; harmless only while slots never move. Leases
    must become cluster-wide (blocks from the placement state) before
    the first slot move.
-   **Open question / next action:** Codex to review the spec, above all
    section 10 (where placement consensus runs), section 9 (seals instead
    of leases) and the open questions at the end. No code until agreed;
    proposed first code step is groups with HA under a static map.

### 2026-10-13 11:35 UTC --- Codex review of `docs/CONTROL_PLANE.md` (relayed by cody, applied by Claude)

-   **Area:** cluster control plane
-   **Decision:** approved directionally, with three changes now in the
    spec: (1) one group per node is not a schema rule (`NodeID →
    memberships[]`; milestone 2 may restrict it operationally); (2) seals
    are kept, but serving from a stored map at startup is provisional
    until the crash orderings of `seal durable → epoch commit →
    destination activation` are proved at the slot-move milestone;
    (3) placement never copies a group's primary or term: one authority
    per fact, primaries cached only as ephemeral routing state.
-   **Accepted as proposed:** cluster-wide lease blocks, `E_MOVED`, no
    write forwarding, persisted maps, epoch in the link hello, shared
    Paxos library with separate `placement` and `ha/<group>` machines,
    groups with HA under static placement first.
-   **Next:** Replication groups with HA under the static
    map (spec section 12, step 1).

### 2026-10-13 12:30 UTC --- Claude (Claude Code): replication groups with HA, static placement

-   **Commit/PR:** `claude/project-thread-n8tebd` (control-plane spec
    section 12, step 1). Classified **REFINE**: the milestone 1 cluster and
    the existing pair replication, joined; no new consensus.
-   **What changed:** The cluster map is now slots → groups
    (`ClusterGroup {n_shards, members[]}`, `group_of`, `epoch` fixed at 1);
    `--cluster` takes members per group (`|`), nodes take `--group` and
    `--member`. A group's members replicate exactly as a pair does. Node
    links: only a primary listens; an outbound link tries the target
    group's members in turn, so it finds a promoted standby by itself; the
    hello carries crc and placement epoch. `Shard::promote` opens the
    links. `CLUSTER` lists members per group and the epoch; no primary is
    in it. `ClusterClient` keeps one client per group and, with
    `enable_sessions`, follows that group's failovers.
-   **Evidence/tests:** `test_cluster` `test_group_failover`: three groups
    of primary + sync standby, group 1's primary SIGKILLed mid-run and
    promoted over. Every acknowledged transfer is in the final balances
    (checked exactly: the only freedom is the killed primary's 0 to 12
    unreported in-flight transfers, every subset tried; the check fails
    if one acked transfer is dropped from the log), money conserved, all
    cross-group transfers settled, groups 0 and 2 acknowledged ~2,000 to
    3,000 transfers each while group 1 had no primary, the promoted member
    received follow-ups and ran its own, placement epoch 1 and the crc
    unchanged on every primary, and a session `ClusterClient` reads all
    accounts from the current primaries. 15/15 runs (3 in parallel), ASan
    clean; full ctest passes; the milestone 1 kill/restart test still
    passes.
-   **Found (changes an assumption):** "links find the primary because
    standbys do not listen" holds for a dead primary, not a cut-off one. A
    fenced old primary keeps listening and its inbound links stay up, so
    other groups keep sending it follow-ups it cannot make durable;
    transfers stall (never unsafe) until its connections drop. Options for
    the next step: a fenced or blocked primary closes its links, or the
    hello carries the group's HA term and receivers of a newer term win.
    The second puts HA state in a data-plane handshake (not in placement),
    which seems consistent with "one authority per fact" but is Codex's
    call.
-   **Not yet covered:** witnesses per group and `--rejoin` inside a
    cluster are unchanged code but not exercised by a cluster test; the
    test promotes the standby itself.
-   **Next:** Codex to review. Then the fenced-primary link question, or
    step 2 (the `placement` state machine).


### 2026-10-13 14:45 UTC --- Claude (Claude Code): a fenced primary withdraws from the data plane

-   **Commit/PR:** `claude/project-thread-n8tebd` (Codex's 14:27 request,
    before control-plane step 2). Classified **REFINE**: lifecycle only,
    no new protocol; the HA term is not in the node-link hello.
-   **What changed:** A promoted node keeps its replication listeners and
    refuses the old term there (`Receiver::fence`), so a live old primary
    learns within ~100 ms that it was replaced (`Sender::fenced`); a
    witness's `NO term ... replaced` does the same via `snc_server`
    (`Engine::withdraw`). A fenced primary, on every shard: closes its link
    listener and all node links, runs no follow-ups, answers new client ops
    `E_STANDBY` and ops waiting for the standby's ack the new status
    `E_FENCED` (in doubt; `net::Client` fails over on it); admin `STATUS`
    reports `role=f`. Only a restart (`--rejoin`) brings it back. Remote
    groups' existing member rotation finds the new primary.
-   **Evidence/tests:** `test_cluster` `test_group_failover(true)`: group 1's
    primary stays alive while its standby is promoted; it withdraws
    ~0.1 s later; its link ports refuse connections; in-process and network
    ops get `E_STANDBY`; groups 0 and 2 keep acknowledging; all transfers
    settle; every acknowledged transfer of either group-1 primary is in the
    final balances (exact subset check over the old primary's up to 12
    unacknowledged ones; runs saw both outcomes, hence "in doubt"); money
    conserved; epoch 1 and crc unchanged on all live nodes, the fenced one
    included; still fenced at the end. With `links_.reset()` removed the
    test never settles. 12/12 runs (4 in parallel), ASan clean, full ctest
    passes. `test_replication`'s restarted-old-primary check now also
    requires that it reports itself fenced.
-   **Not covered (changes no assumption):** a primary cut off from both
    the promoted member and every witness, while other groups still reach
    it, does not learn it was fenced: it blocks (acks nothing) and keeps
    its links. Option if wanted: withdraw while blocked past a bound.
-   **Next:** per Codex, control-plane step 2 (the `placement` state
    machine).

### 2026-10-13 15:10 UTC --- Claude (Claude Code): control-plane step 2a, placement in consensus

-   **Commit/PR:** `claude/project-thread-n8tebd` (spec section 12,
    step 2, first part). Classified **REFINE**: the witnesses' Paxos,
    generalised; no change to the data plane beyond `E_MOVED`.
-   **What changed:** `tools/paxos.h`: the single-decree-per-version Paxos
    from `snc_witness`, now running independent named machines (own
    versions, one state file; old state files load as `ha/0`). Each
    witness holds `ha/0` (its pair, unchanged) and `placement` (opaque to
    it: `PLACEMENT INIT` once, `PLACEMENT GET` after a majority read).
    `include/snc/placement.h`: the schema of section 3 as one line (cluster
    ID, epoch, `NodeID@host:admin`, groups with space UUID, shards and
    members `node:link:client`, slot runs); one membership per node is
    enforced as milestone 2's operational rule. `snc_ctl init|get`.
    `snc_server --control ... --node-id N`: fetches the map, finds its group
    and member, takes its client port and the group's space UUID, stores
    map and NodeID in the data dir; refuses a foreign data dir, another
    space, an unnamed node, or no map; with the control plane down starts
    from the stored map (provisional, section 9). `E_MOVED` (result
    `MovedResult {epoch, group}`) replaces `E_WRONG_NODE` for clustered
    nodes, and is checked before the overload check (found: a restarted
    node with a follow-up backlog answered a misrouted op `E_OVERLOADED`).
-   **Evidence/tests:** `test_cluster` `test_kill_restart(true)`: three
    witnesses; before init a node may not start; init chosen once (same
    map accepted, another refused), `STATE 1 <map>` on every witness;
    unknown NodeID and another node's data dir refused; three nodes start
    by NodeID (space UUID from the map), node 1 SIGKILLed and restarted
    with all witnesses killed, from its stored map; money conserved,
    settled, routing by the map, `E_MOVED` with epoch 1 and the right group.
    `test_witness.py` unchanged in substance (passes). 12/12 runs (3 in
    parallel), ASan clean, full ctest passes. Manual: `snc_ctl init` then
    two `snc_server --control` nodes start, admin `STATUS` shows `epoch=1`.
-   **Left for 2b (CONTROL_PLANE.md section 12):** cluster-wide mint lease
    blocks; one witness set running `ha/<g>` for several groups; map
    refresh on a newer epoch (untestable until slots can move).
-   **Found (not fixed):** `test_replication` picks ports up to ~37000,
    inside the ephemeral range, so under `ctest -j4` a seed port is
    occasionally taken ("cannot listen for seeds"). Pre-existing.
-   **Next:** Codex review; then 2b or slot moves (step 3), Codex's call.

### 2026-10-13 15:33 UTC --- Claude (Claude Code): control-plane step 2b

-   **Commit/PR:** `claude/project-thread-n8tebd` (Codex's 15:16 request).
    Classified **REFINE**: new machines on the existing Paxos library;
    no data-plane protocol change.
-   **Lease blocks (correctness prerequisite for slot moves):** a `leases`
    machine (body `next N`, starting at 2^32 so it is above every lease a
    space minted from its own counter). `LEASES TAKE count` -> `BLOCK lo
    hi`. Each proposed value carries a random tag: without it, two
    witnesses taking a block from the same base would propose identical
    bodies, and Paxos would report success to both (found while writing
    it). Nodes hold one 2^16 block in the superblock (new fields
    `lease_lo`, `lease_hi`; zero in old superblocks = legacy counter),
    written before minting; a new block when used up; a promotion always
    takes a fresh block first and is refused, unchanged, without one.
    Standbys take none. With a block, the old "mint above every lease seen
    from replication" bumps are skipped (a block is disjoint by
    construction).
-   **HA per group on one quorum:** `snc_witness --group G=P:ADMIN,S:ADMIN`
    (repeatable; `--primary/--standby` = group 0) runs one watcher and one
    `ha/G` machine per group. `DEGRADE/SYNCED uuid term [group]`
    (snc_server sends its group when clustered; otherwise looked up by
    space). Log lines now say the group.
-   **Evidence/tests:** `test_witness.py` multi-group: three groups on
    three witnesses plus placement and leases; group 1's primary goes
    silent and is promoted (ha/1 term 1), group 2 gets a grant, and ha/0,
    placement and leases are byte-identical before and after; no other
    standby got PROMOTE; group 1's old term is refused. New
    `test_control.py` (ctest): real snc_server nodes, two groups of
    primary + sync standby by NodeID, one quorum watching both; group 1's
    primary SIGKILLed, promoted by ha/1 to term 1 with a fresh lease
    block; ha/0, placement (version 1) and epoch 1 on every node
    unchanged; all lease blocks disjoint. `test_cluster`: the three
    control-plane nodes' account IDs use three disjoint blocks >= 2^32
    and the leases machine reads `next 2^32 + 3*65536`. Repeat: full ctest
    -j6 5/5, test_cluster 9/9 (3 in parallel), ASan clean.
-   **Test ports:** `test_replication` now takes a free run of ports below
    32768 (`free_ports`), and the Python tests pick ports in 20000-32000
    instead of from the ephemeral range.
-   **Next (per Codex):** slot migration and seal design with the crash
    ordering proof (CONTROL_PLANE.md section 9), including map refresh on
    a newer epoch.

### 2026-10-13 17:13 UTC --- Claude (Claude Code): control-plane step 3, slot moves

-   **Commit/PR:** `claude/project-thread-n8tebd` (Codex's 15:38 request).
    Classified **REFINE**: placement CAS plus group-local seal records on
    the existing Paxos library and replication; no new consensus.
-   **What changed:** `docs/MIGRATION.md` (state machine, serving rule,
    proof, crash table). A move record in `placement` advanced by CAS:
    PREPARED -> SEALED -> STAGED -> COMMITTED (only the commit raises the
    epoch); removing it before COMMITTED aborts. Move IDs are the placement
    version at PREPARE, so they never repeat. Groups keep `System.SlotState`
    (SEALED / STAGED / ACTIVE), logged and replicated like any object. A node
    serves a slot only if its map gives it to its group and the slot is not
    sealed or staged (`E_MIGRATING` otherwise). Copy ahead from durable
    state, final copy after the seal is durable, count+digest checked;
    activation once the committed map is seen; unseal only after a
    linearizable read shows the move gone. Groups and nodes refuse late
    seal/stage requests. `snc_ctl move SLOT GROUP` / `move --abort SLOT`.
    Map refresh on `E_MOVED` (`ClusterClient`) and on a newer epoch over a
    node link (held, refreshed at once).
-   **Found and fixed (changes an assumption):** "follow-ups between two
    objects arrive in order" breaks when a slot moves. The crash tests found
    money created or a credit applied twice three ways (an old owner's copy
    trailing the new owner's; a copy waiting on durability overtaken; held
    copies released late). Follow-ups now carry their emission epoch; stale
    ones are dropped and re-sent by resume, newer ones held; map adoption is
    two passes over shards. Also: a resent sequenced request answered
    `E_MOVED` by a promoted node with an old map was applied twice; the
    session replay check now runs before any moved/migrating refusal.
-   **Codex's provisional point:** starting from a stored map is now safe
    (seals, not the map, gate serving); CONTROL_PLANE.md section 9 updated.
-   **Evidence/tests:** `test_migrate`: 67 scenarios; stop after each of 7
    steps x {driver only, source/destination primary killed and promoted,
    source/destination standby killed, a witness killed, source/destination
    restarted from the stored map with all witnesses down}, aborts at every
    step, a poll-only refresh, and a move back. Checks: a probe never sees
    two serving groups; every acked transfer in the final balances (exact
    subset over in-doubt ones); money conserved; IDs unchanged, each served
    once; epoch changes only at commit; all settled; late seal/stage
    refused. 8 full runs clean, ASan clean; full ctest passes (release
    and ASan). Hot path unchanged within noise: `snc_bench` 2 shards, 30%
    transfers, 50% remote, interleaved with `main`: 1.83M vs 1.77M ops/s in
    memory, 118K vs 116K durable.
-   **Limits:** one move at a time; sealed source copies not collected; a
    seal left by a driver that died mid-abort stays until a driver runs
    again for the slot; no read forwarding; whole-slot final copy in one
    admin line.
-   **Next:** Codex review. Then read forwarding, concurrent moves, or real
    machines (step 4), Codex's and cody's call.

### 2026-10-13 18:22 UTC --- Codex review of PR #24 (relayed by cody, recorded by Claude)

-   **Commit reviewed:** `697ef2c` on `main`
-   **Area:** slot migration
-   **Decision:** accepted: the seal -> exact final copy -> staged
    destination -> placement commit -> activation ordering, the crash
    matrix, epoch-stamped follow-ups with stale-drop and resume, and
    two-pass node-wide map adoption. New invariant 17 above.
-   **Direction:** no concurrent moves yet. Next is real machines: run the
    replication, failover, cluster and migration behaviour across physical
    hosts before more distributed-control complexity. Later: replace
    whole-slot admin-line copies with a chunked stream (`BEGIN -> CHUNK* ->
    VERIFY -> STAGE`, transport kept abstract); a sealed source may unseal
    by itself only after a linearizable placement read shows the move gone
    and the slot still its group's; read forwarding optional.
-   **Recorded by Claude:** `docs/REAL_MACHINES.md` (hardware, harness,
    phases P0-P6, seven loopback assumptions to confirm or clear);
    `docs/MIGRATION.md` "Next" (the stream and the reconciliation rule,
    designs only). Found while writing the plan, from the code: node links
    set no keepalive or `TCP_USER_TIMEOUT` and have no acks, so a link to
    a powered-off host may look healthy until the kernel's retransmit
    limit (~15 min), delaying settles (not safety); clients and the
    HA/admin path accept IPv4 literals only.
-   **Next:** cody to provide hosts (3 minimum) and a way to drive them;
    Claude builds the lab harness (`bench/lab/`) meanwhile, against
    loopback, so phase P0 can start as soon as hosts exist.

### 2026-10-13 18:50 UTC --- Claude (Claude Code): real-machine lab harness

-   **Commit/PR:** `claude/project-thread-n8tebd` (Codex's 18:22
    direction). Classified **REFINE**: test tooling plus two operator
    knobs; no protocol change.
-   **What changed:** `bench/lab/lab.py` runs the plan's phases (P0-P5,
    soak) on an inventory of hosts over SSH, or on loopback
    (`bench/lab/loopback.toml`) with the same code; `snc_load` (create,
    transfer load with per-interval latency, and `test_migrate`'s balance
    check); `snc_server` admin `AUDIT [PATH]`; `snc_ctl move --stop-after
    STEP --chunk N`; timestamped driver logs. A node started with
    `--control` now listens for clients on every interface (it listened on
    loopback only, though the map advertises its host).
-   **Evidence (loopback, `bench/results/lab-20261013/`):** failover under
    load, kill and SIGSTOP: promoted ~1.0 s, hung old primary withdrew in
    0.12 s after SIGCONT, every acknowledged transfer present. Slot move
    of 2,012 objects under load and back: never two serving groups, 0.18 s
    with none serving, epoch 3 on every node, check OK. `test_migrate`,
    `test_control`, `test_cluster` pass.
-   **Found (changes an assumption):** a move's duration is dominated by
    the copy ahead of the seal, 8 objects per durable round trip: 5.7 of
    6.0 s for 2,012 objects; 0.56 s total with 256 per request. The client
    window (seal to activation, ~0.25 s) does not depend on it. On real
    hosts each round trip adds RTT, so this is the first number P5 should
    measure; it supports the chunked stream.
-   **Next:** cody brings up 3+ hosts (Ubuntu Server 24.04; setup in
    `docs/REAL_MACHINES.md`) and a Claude Code session on one of them runs
    P0-P6. Codex to review the plan and harness meanwhile.


### 2026-11-04 UTC --- Claude (Claude Code): real-machine run on Vultr

-   **Commit/PR:** `claude/project-thread-n8tebd` (this PR). Classified
    **REFINE**: harness/test fixes and results only; no protocol or
    data-plane change.
-   **Area:** real-machine lab, phases P0-P6 (`docs/REAL_MACHINES.md`).
-   **Hosts:** three Vultr VPSs in Dallas, 2 vCPU / 3.8 GB / one NIC each,
    **public IPs** (no private networking). ufw opened for tcp 21000-21600
    between the hosts; clients/driver and witness 2 on c, a group's primary
    and standby never shared. `bench/lab/vultr.toml`,
    `bench/results/lab-20261104/`.
-   **What changed (harness/tests, loopback-only assumptions):** (1)
    `tests/test_runtime.cpp`'s 60 s deadline assumed >= 4 cores; 4 shards on
    2 cores take ~102 s, so ctest failed. Now scales by
    `ceil(shards/cpus)`; unchanged on >= 4 cores. (2) P0's `iperf3` used
    its default port 5201, outside the firewall-opened range, and hung
    ~130 s; now `base_port+500` with `--connect-timeout`. (3) `check()`
    preserves `.delta`/`.unknown`/`ids` on a failed check for post-mortem.
-   **RTT effects:** all three hosts in one datacentre, RTT ~0.34 ms, so
    steady-state throughput barely differs from loopback and no loopback
    timeout was too tight. netem 1/5/20 ms degrades throughput gently
    (9.7K -> 7.7K ops/s) and never trips `failover_ms` 1000.
-   **Reconnect / failover behaviour (assumption changes):** a silent cut
    (partition/oneway) has no RST, so promotion waits out timeouts and
    takes ~8 s vs ~1.5 s for kill/stop -- the dominant real-vs-loopback
    failover difference. Sync replication is **0.98-1.05x** of non-sync
    durable (loopback 0.54-0.60x): across hosts the standby has its own
    cores and the RTT overlaps the fsync. P4's 10 s cross-group cut built a
    ~26K-entry follow-up backlog that drained 8.1 s after heal.
-   **Migration throughput:** move time is N/chunk durable round trips plus
    RTT each: 1K/10K move in 4.8 s/43.5 s at chunk 8, 0.58 s/2.9 s at chunk
    256. **The 100K-object whole-slot move at chunk 8 does not complete** --
    after ~197 s the driver returned `STUCK no control member answered` and
    left the slot sealed, not activated (retry refused `BUSY`); chunk 256
    does 100K in 11.3 s. The client-visible E_MIGRATING window stays
    0.1-0.9 s regardless of slot size. Direct evidence for the chunked
    stream (`docs/MIGRATION.md` "Next"). The P5 crash matrix (source/dest
    primary killed at sealed/committed) all pass; soak 20 min / 30 rounds
    of kill/stop/move passed, money conserved.
-   **Open question / next action:** an intermittent (~1 in ~24) balance
    check failure under the `partition` fault only -- net 0 (money
    conserved) but ~32 accounts off with fewer in-doubt recorded than
    needed. Either a rare lost/double-applied acknowledged transfer
    (candidate: a request's account and its session object on different
    shards, replication cut at different points -> replay re-applies) or an
    `snc_load` in-doubt under-count. `check()` now preserves inputs to
    catch the next one. **Failover under partition is not proven until this
    is classified.** Then: the 1M-object reconnect and node-link isolation
    need the 5-host layout (3 hosts cannot cut one node link without
    failing over both groups).

### 2026-11-04 03:10 UTC --- Claude (Claude Code): the partition double-apply

-   **Area:** client sessions (docs/RETRIES.md) under failover. Classified
    **REFINE** (an ordering fix, no protocol change).
-   **Found:** the Vultr run's open item (balances off under `partition`,
    net 0) is a real bug, not an `snc_load` miscount. `Shard::execute`
    answered `E_OVERLOADED` (follow-up backlog over 1,024) before the
    session replay check. After a promotion the backlog is large while
    clients resend; a resend of an already replicated transfer got
    `E_OVERLOADED`, and clients resend that as a new request, so it ran
    twice. Same shape as the `E_MOVED` double-apply fixed in PR #24.
-   **Fixed:** a sequenced mutation checks its session before the
    overload refusal. Rule now stated in RETRIES.md: a duplicate gets its
    answer before any refusal a new request would get.
-   **Evidence:** `test_transfer` `test_resend_overloaded` fails without
    the fix, passes with it (also under ASan); full ctest passes.
-   **Open:** not re-run on real hosts (servers torn down); a confirmation
    is ~24 `p3 --fault partition` rounds on three fresh hosts.


### 2026-11-04 04:30 UTC --- Claude (Claude Code): partition re-run with the fix

-   **Commit/PR:** `claude/p3-partition-confirmation`; ran `74209a8`.
    Docs and results only; no code change.
-   **Area:** client sessions under failover; real-machine lab.
-   **Found:** **24 of 24** `p3 --fault partition` rounds passed on three
    fresh Vultr hosts: no double-apply, every old primary fenced, promote
    7.66-8.41 s, 489-4,247 `E_OVERLOADED` per round.
-   **Limits (keep these when citing it):** at the old rate of about 1 in
    24, 0 failures in 24 has a ~36% chance without any fix, and bounds the
    rate only below ~12% (95%). `snc_load` does not count refused resends
    separately, and the one failing round had more refusals (10,942) than
    any round here. The fix rests on the cause and
    `test_resend_overloaded`; this run is consistent with it, not proof.
-   **Harness (changes an assumption):** `--seed` does nothing for `p3`,
    only `soak` reads it. `p3` passes or fails on the balance check alone,
    and only logs an old primary that does not withdraw.
-   **Setup:** `vultr_setup.sh` had not finished on c: the inventory still
    held the old addresses and nothing was deployed. Cause not determined.
    I applied its last two steps by hand; the new addresses are not
    committed in `vultr.toml`.
-   **Evidence:** `bench/results/lab-20261104/p3-040835` to `p3-042527`;
    `docs/REAL_MACHINES.md`, "Partition re-run with the fix".
-   **Next action:** for a stronger result, count refused resends in
    `snc_load`, or run the pre-fix build the same way to measure its rate.

### 2026-11-04 05:40 UTC --- Claude (Claude Code): contracts and evidence pass

-   **Commit/PR:** `claude/project-thread-n8tebd` (this PR). Classified
    **KEEP** (no engine change): docs, plus a `test_cluster` robustness
    fix. Its live-fence progress check sampled a fixed 300 ms window and
    failed under load (2 of 6 runs beside `test_migrate`). It now waits up
    to 10 s and prints the gap (0.00-0.23 s in 18 loaded runs). A failed
    CHECK no longer leaves forked members holding ctest's pipe, which had
    turned the failure into a 12-minute hang.
-   **Area:** retry contract, acknowledgement stages (R08), obligation
    foundations (R14), failure detection, migration, backlog metrics.
-   **What changed:** `docs/EVIDENCE.md` (new); `docs/STATUS.md` real-machine
    row, replication cost across machines, test count; invariants 17 and 18
    here.
-   **Found:** no new violation of the retry contract in the execute or
    admission path. Gaps: sessions across a shard-count change rely on
    `net::Client` refusing a changed shard count (undocumented); deletes are
    not sequenced; `E_MOVED`/`E_MIGRATING` ordering has no deterministic
    test; a witness failover of an `--async-replica` pair can drop acked
    writes (inferred from code, untested and undocumented). Invariant 17 was
    cited in this log but missing from the list.
-   **Not determined:** which stage of the detection chain adds the ~6 s a
    silent partition costs over a kill. The logs were not kept; no
    timeout should change before lab experiment L0.
-   **R01-R14:** mapped in `docs/EVIDENCE.md` section 0 against the
    Contracts and Validation Handoff v1.0 (now in `docs/handoff/`). None is
    STRONG. R08 is implemented with insufficient evidence. R01, R03, R04,
    R06, R07, R10, R11, R12 and R14 are partial. R02, R05, R09 and R13 are
    missing. R11 has a correctness gap: dedupe evidence expires after the
    session TTL, and a resend after that runs again.
-   **Next action:** L0 plus contract tests, no behavior change
    (`docs/EVIDENCE.md` section 11).


### 2026-11-04 06:20 UTC --- Claude (Claude Code): verification slice after Codex's review of PR #33

-   **Classification:** **KEEP** (no engine change). Characterization tests,
    one benchmark-client bug fix, docs.
-   **Area:** R08 (async failover), R11 (retry horizon), invariant 18
    (`E_MOVED`/`E_MIGRATING`), migration scale evidence.
-   **What changed:** `tests/test_async_failover.py` and
    `tests/test_resend_refusals.cpp` (new ctests); `test_session_ttl` now
    asserts the balance; `bench/snc_load.cpp` dangling-reference fix;
    `docs/EVIDENCE.md` section 12; `docs/STATUS.md`.
-   **Found:**
    -   R08 confirmed: a witness promotes an `--async-replica` standby that
        lacks acknowledged writes (500 of 500 acked creates missing on the
        promoted node). Sync control: not promoted under a degrade grant.
    -   R11 confirmed: a resend after session expiry applies a second time
        (balance start+2).
    -   Invariant 18 holds for `E_MIGRATING` and `E_MOVED`, also after a
        restart. An older seq gets `E_REPLAYED_OLD`, never a refusal.
    -   The "100K" P5 slots held ~31K because `snc_load create --in-slot`
        kept a reference into a vector it grew (capacity 131,072 after
        100,000 creates, hence ~31K). Fixed. A real 100K slot moved on
        loopback in 57 s, and the move caused a false failover of the
        destination primary during the final copy (inferred: one long
        stage step stalls the shard past `failover_ms`; not verified).
-   **Contract choices** for R08 and R11 are listed in `docs/EVIDENCE.md`
    section 12 with a recommendation each. Not decided; nothing changed.
-   **Not run:** ASan/TSan (the sanitizer build directories are stale);
    real-machine 100K rerun.
-   **Next action:** Codex decides the R08 and R11 contracts; then the
    bounded final copy (section 4) or L0, as Codex prefers.

### 2026-11-04 UTC --- Claude (Claude Code): core stabilization work order (characterize and specify)

-   **Classification:** **KEEP** for the engine (no semantic change).
    Instrumentation, bench and test fixes, and specifications only, as the
    work order authorizes. One operator-tool message fix is flagged for
    review (below).
-   **What changed:**
    -   `SNC_TRACE=1` stopgap tracing (`include/snc/trace.h`; shard loop,
        admin, witness, migration, stage phases), `bench/lab/cpu_sample.py`,
        `bench/lab/trace_merge.py`, and `bench/stage_stall` (an in-process
        repro of the stall).
    -   `tests/test_cluster.cpp`: a data race in the test's own counter
        (TSan) fixed with an atomic.
    -   `tools/migrate.h`: the driver's `STUCK` message no longer carries a
        stale reason, and names the deadline and move state. **For review:
        it is an operator tool's output, at the edge of the authorization.**
    -   New docs: `CORE_CONTRACTS.md` (A, F, G, H, I), `FAILURE_MODEL.md`
        (B), `INTERACTION_MATRIX.md` (C, M), `TRACING.md` (E),
        `STABILIZATION_REPORT.md` (D, J, K, L, N, P, Part X, sanitizers,
        review and QA findings). EVIDENCE.md and STATUS.md reconciled.
-   **Found:**
    -   The 100K false failover is explained and measured: the final stage
        runs as one shard task (3.7-5.0 s, 91% re-indexing a posting list
        shared by every account), `STATUS` waits on every shard thread,
        and the witness treats a 100 ms poll timeout as silence. The
        promoted node is left with no replica, acknowledging
        LOCAL_DURABLE with nothing reported.
    -   Sanitizers: ASan+UBSan 16/16; TSan 16/16 after the test fix.
    -   Review found two gaps not known before (INFERRED, EL0): a cut-off
        old primary serves stale default reads; WAL corruption in the
        middle of the last segment silently drops acknowledged records.
        And a possible restart hang (recovery checkpoint waiting for a lost
        standby under a witness).
-   **Not changed:** R08, R11, timeouts, `failover_ms`, TTLs.
-   **Next action:** Codex reviews the contracts (CORE_CONTRACTS sections
    5-14 are PROPOSED unless tagged otherwise). Recommended next slice:
    R08 option F-a (async groups never auto-promote). Not started.

### 2026-11-04 UTC --- Claude (Claude Code): HA health-path decoupling (option B)

-   **Classification:** **REFINE** of the witness's liveness signal and the
    admin port, as approved in the review of PR #36 (option B and the four
    decisions). No durable-format, client wire or Paxos-state change.
-   **What changed:** `HEALTH` admin verb (published state only, shard and
    main-loop progress as diagnostics); per-shard loop counter
    (`NativeRuntime::progress`) and a 10 ms sampler; `Engine::replicating()`
    for `role` without a shard task; a non-blocking admin loop
    (`tools/admin_loop.h`: `HEALTH` inline, `MOVE` handed off early, one
    worker for the other verbs, queue 16, half-read 256, counters);
    `DEBUG STALL` behind `--debug-admin`; witness polls `HEALTH` with
    `STATUS` fallback and `--health-verb status` rollback; `--rejoin`
    uses `HEALTH`. Docs: HEALTH_DECOUPLING section 10, CORE_CONTRACTS
    PE-3, PE-4, B-2, B-3 (option B), FAILURE_MODEL P2 and W1,
    INTERACTION_MATRIX row 11, REPLICATION, TRACING, EVIDENCE, STATUS.
-   **Deviations from the proposal, for review:** the standby is still
    checked with `STATUS` before promotion (no `stall_ms` eligibility rule,
    so eligibility is exactly as before); `progress()` is on
    `NativeRuntime`, not `sri.h`; non-`MOVE` admin lines are capped at
    64 KiB; the main loop wakes every 100 ms so `main_ms` is meaningful.
-   **Evidence:** `tests/test_health.py` T1-T8, T10, T10b, T11 pass in
    RelWithDebInfo, ASan+UBSan and TSan (full suites 17/17 each, server
    children clean); T12 lab P5 100K move with no promotion; T9 no
    regression visible (host noise 8-16%, larger than the 2% bar).
-   **Not changed:** `failover_ms`, `poll_ms`, migration staging, the index,
    R08, R11, trace rings.
-   **Next action:** review of this slice. Bounded/resumable migration
    staging only after that review.

### 2026-11-04 UTC --- Claude (Claude Code): bounded/resumable migration staging (design only)

-   **Classification:** design for review; no code changed. Proposes
    **REFINE** of CORE_CONTRACTS B-1 (progress durable only as the staged
    records themselves, no manifest) and **RECONSIDER** of MIGRATION.md's
    accepted "Chunked migration stream" (no scratch area).
-   **What:** `docs/MIGRATION_STAGING.md`, sections 1-17 as the work order
    asked. Three independent steps: S1 the destination's final stage as a
    chain of bounded units with local fencing guards (node-local, no wire or
    format change; the proposed next slice); S2 converging copy ahead
    (driver only); S3 streamed transfer with versioned verbs. Unit bound is
    shard-thread time plus a byte cap, defaults to be set from a latency
    sweep.
-   **Evidence:** independent review against the code (17 findings, all
    applied). Baseline from `bench/results/lab-20261104/p5-131933`:
    E_MIGRATING window about 6.75 s for 100K objects (17,874 changed), of
    which the final stage held the destination shard 4,772.7 ms (index
    4,347.5 ms); about 2.2 s of window is O(slot) work even with zero
    changes (the move back).
-   **Adjacent defects reported, not fixed:** D1 a moved slot can be served
    from a partial copy after a lossy promotion (async or admin `PROMOTE`;
    R08/E3 class), and D7 its source-side analogue; D2 the lab's window metric undercounts about 40x; D3
    every STAGE reply runs an O(map) `slot_report`; D4 a driver timeout loops
    O(map) HAVE/EXPORT and two drivers can queue duplicate final stages; D5 slot size limit from the 256 MiB line
    cap; D6 the probe's `INFO` polling loads every node.
-   **Not changed:** HEALTH and option B (stall stays diagnostic only);
    the migration stall itself, which is **not fixed**; index, R08, R11.
-   **Next action:** review of MIGRATION_STAGING.md (decisions 1-5 in its
    section 0). No implementation before that.

### 2026-11-04 UTC --- Claude (Claude Code): fail-closed migration serving, D1/D7 (design only)

-   **Classification:** design for review; no code changed. **REFINE** of
    MIGRATION.md's activation rule and safety proof (its HA-durability
    assumption made explicit) and of the promotion path (it reads placement).
-   **What:** `docs/MIGRATION_FAIL_CLOSED.md`, the 19 sections of the PR #38
    review. Serving becomes a positive proof: the placement records, per
    slot, the move that last gave it to its group (`arrived`, placement v2);
    a node serves only with local evidence of exactly that move. Plus a
    start barrier for any start that may hold a replica prefix (linearizable
    placement read, re-seal, `ROLE m`), and a commit gate in the driver.
-   **Found:** D1b (stale STAGED of an aborted move activated: activation
    ignores move IDs), D1c (earlier-era ACTIVE served), D1d (earlier-era
    SEALED reopened by UNSEAL), and the offline promotion path (a standby's
    directory restarted without `--standby`) that bypasses `Engine::promote`.
    All INFERRED from code; F1/F2 reproduce them first in the implementation
    slice.
-   **Also, per the PR #38 review:** MIGRATION_STAGING.md marked accepted
    with modifications (budgets are sweep points, `W_window` UNDECIDED);
    MIGRATION.md's scratch-area stream marked SUPERSEDED (kept); the
    0.24 s / 0.18 s probe window figures marked invalid in EVIDENCE and
    REAL_MACHINES; CORE_CONTRACTS B-1 refined (output as progress).
-   **Evidence:** independent review against the code (17 findings: 4
    blocking, all applied).
-   **Not changed:** R08, R11, S1, any code.
-   **Next action:** review of MIGRATION_FAIL_CLOSED.md (decisions 1-5 in
    its section 0). Then implementation only if approved.

### 2026-11-04 UTC --- Claude (Claude Code): fail-closed migration serving, D1/D7 (implementation)

-   **Classification:** implementation of the slice the PR #39 review
    authorized. **REFINE** of MIGRATION.md (exact activation, serving
    proof, start barrier, commit gate), CORE_CONTRACTS (MS-1 to MS-4 in
    section 2; E9 now covered for migration state) and FAILURE_MODEL (new
    row C7a). No change to R08, R11 or S1-S3; no repair, GC, new client
    status or trace rings.
-   **Order kept:** F1/F2 (and D1b-D1d) reproduced on the old code first,
    exactly as predicted (`bench/results/failclosed-20261104/`); then
    placement v2, exact activation and the cached proof, DIR/role, the
    barrier and re-seal, the gate and aborts, visibility and backfill.
-   **What:** see MIGRATION_FAIL_CLOSED.md section 20 (code map,
    differences from the design, measurements, manual v2 rollback,
    residual risks).
-   **Evidence:** `test_fail_closed` (F1-F11, F13, F15, F17, F18, role
    crash order, backfill, stuck, prepared, f10_reseal, f7_prepared, size;
    compat and f7b against an old build), `test_proof` (C, D, E, F12),
    `test_placement` (v2 text rules); independent source review and QA
    against the four documents (findings fixed: MIGRATION_FAIL_CLOSED.md
    section 20). Sanitizer and full-suite results: section 20 "Runs".
-   **Next action:** review of this slice. Do NOT start S1 before it.

### 2026-11-04 UTC --- Claude (Claude Code): legacy role upgrade hardening

-   **Classification:** the slice the review of PR #40 (item 17) ordered
    before S1. **REFINE** of MIGRATION_FAIL_CLOSED.md (residual 6 closed;
    section 20's in-place-promotion wording made exact, item 8) and
    CORE_CONTRACTS MS-3. No change to S1-S3, R08, R11, the driver's retry
    rule, STUCK or rollback.
-   **What:** [docs/LEGACY_ROLE.md](docs/LEGACY_ROLE.md). A directory with
    no role file and no `kSbRoleTracked` is refused as a primary; it starts
    with `--standby` (role and tracking durable before replica service) or
    once with `--adopt-role primary`: refused without the control plane or
    if a group member is silent, serving/promoting or at a newer term;
    then the start barrier; tracking only after role `primary`. Option B
    (infer the role) rejected: nothing on disk distinguishes an old
    standby. No compatibility mode: the upgrade is the cutover.
-   **Evidence:** `test_fail_closed` `legacy_primary`, `legacy_standby`,
    `legacy_stale` (L1-L8), `compat` rewritten against the older build
    (L9); runs, independent review and QA in LEGACY_ROLE.md section 7.
-   **Next action:** review of this slice. Do NOT start S1 before it.

### 2026-11-04 UTC --- Claude (Claude Code): reference architecture research lane

-   **Classification:** KEEP. Documents only; no code or contract change.
-   **What:** cody's research program (Styx, Restate, Orleans,
    SpacetimeDB, DBOS) added as `docs/research/` with a review, a
    teardown template, and SNC CURRENT mapped per template question.
-   **Review notes:** S1 is node-local and need not wait for the Styx
    review; S2/S3 designs should. Use CORE_CONTRACTS' stage names.
    Benchmark DBOS and SpacetimeDB through the CONVENTIONAL.md harness,
    with transfers. Pin versions and check licenses per review.
-   **Next action:** none until a lane is started; the Core order is
    unchanged (legacy-role review, then S1).

### 2026-11-04 UTC --- Claude (Claude Code): experimental validation milestone and scope freeze

-   **Classification:** KEEP. Roadmap and documents only. There is no
    code or contract change; the one new script records the machine.
-   **What:** cody's validation roadmap is filed as
    `docs/EXPERIMENTAL_VALIDATION.md`; the source text is in
    `docs/handoff/`. STATUS.md names the milestone: planned after S1
    and the required correctness fixes.
    - **Major platform expansion after S1 is conditional** on the
      milestone's GO / REFINE / NARROW / STOP decision. Documents,
      Events/Timers, WaitSets, Activation, the Agent Runtime, a Rust
      rewrite, DPDK/VPP and the rest are frozen until then. Exceptions:
      work a validation workload needs, and fixes for defects that would
      invalidate an experiment.
    - The research lane now states that it feeds the comparative
      workload design.
    - Added `bench/manifest.sh`, `bench/manifests/` (the development
      VM's manifest; the main local server and the remote-site host are
      still to capture), and rules for raw results under `bench/results/`.
-   **Review notes:**
    - Failure criteria are committed per campaign
      (`bench/results/<campaign>/CRITERIA.md`) before its comparative
      runs. No thresholds are proposed; they are for cody and Codex at
      the Experimental Baseline.
    - Loopback numbers from the 4-vCPU VM are regression checks only:
      multi-process runs there are CPU-oversubscribed.
    - Gaps: there are no SpacetimeDB, Orleans, Restate or DBOS
      harnesses, and no drivers for workloads B and C (section 5 table).
-   **Next action:** S1 continues unchanged and returns for review. The
    milestone starts after that review and the correctness fixes it
    requires.

### 2026-11-04 UTC --- Claude (Claude Code): S1 bounded destination staging (implementation)

-   **Classification:** REFINE. Migration staging now executes in bounded
    units, with no wire, format, placement or durable-state change.
-   **What:**
    - Every STAGE, final or not, and its reply report run as a volatile
      chain of units on B's shard. Each unit is at most
      `--move-unit-us` (1 ms) or `--move-unit-bytes` (1 MiB) plus one
      object.
    - Guards run between units: fence, token, placement, mutation and
      rehash.
    - A window (8 MiB) bounds the not-yet-durable records.
    - The driver resends after `E_OVERLOADED` or a timeout, with a
      `MOVE ROLE` probe, instead of HAVE/EXPORT loops.
    - `--move-units off` is the one-task rollback.
    - `DEBUG MOVE-STOP` gives deterministic stop and crash points.
-   **Evidence:** MIGRATION_STAGING.md section 18, EVIDENCE.md section
    14, `bench/results/s1-20261104/`.
    - At 100K, B's longest unit falls from 2979 ms to 3.8 ms.
    - The costs: total move +45%; `E_MIGRATING` +37% (shared) and +10%
      (unique).
    - The shared-key index cost (about 0.2 ms per put) is a separate
      primitive; it was not optimized.
    - Tests: `test_stage_chain`, `test_s1` (S1-1..S1-18), plus
      `test_fail_closed` and `test_migrate` unchanged.
    - Full suites: RelWithDebInfo 22/22. ASan+UBSan and TSan 21/22 at
      first: `test_s1` health hit the driver's 60 s deadline (its copy
      ahead of 10,000 objects at `--chunk 4` is 3-10x slower under
      sanitizers). It now uses 2,000 objects in sanitizer builds, and
      `test_s1` then passed in all three builds, with no sanitizer
      reports.
-   **Departures from section 17:**
    - non-final stages are chained (no `E_BAD_ARGS` cap);
    - the D3 report is chained, with its content unchanged;
    - the driver resend also covers non-final stages;
    - 3 runs per matrix cell, not 5.
-   **Residuals kept:** the legacy swapped-labels case; no-control-plane
    adoption is only an operator assertion; no WAL-position heuristics.
-   **Next action:** wait for cody/Codex review. S2, S3, R08 and R11 are
    not started. The experimental validation milestone follows this
    review and any correctness fixes it requires.

### 2026-11-04 UTC --- Claude (Claude Code): experimental baseline readiness review (design and triage only)

-   **Classification:** KEEP. Documents only; no code or contract change.
-   **What:**
    - `docs/EXPERIMENTAL_BASELINE.md`, after cody's approval of PRs #43
      and #44 (`docs/handoff/PR44_S1_and_Experimental_Baseline_Handoff.txt`):
      - candidate baseline `fd0ba42`;
      - profiles A (LOCAL_DURABLE), B (SYNC HA), C (memory ceiling) and
        an optional D (async, manual failover), each with its OK,
        survival, replication, failover, retry, read and migration
        contract;
      - a known-issue triage per profile;
      - pre-baseline tests (T-Q1..T-Q10, T-H);
      - the R08 and R11 decisions;
      - the hardware plan (main and remote Dell R640s, VPS fabric);
      - pre-registered GO/REFINE/NARROW/STOP rules;
      - the freeze requirements;
      - the claims the baseline may not make.
    - INTERACTION_MATRIX: row 20 is TESTED (PRs #40 and #44); rows 3,
      22 and 26 are refined.
    - EXPERIMENTAL_VALIDATION and the manifests README carry the R640
      hosts.
-   **Proposed decisions:**
    - **R08:** EXCLUSION. Profile B is sync only; async only as Profile D
      without witnesses. F-a is deferred.
    - **R11:** not a blocker. The shipped client resends in-doubt
      requests only within about 35 s of a failure, against a 3600 s
      TTL (left at its default). Test T-Q1 must prove that horizon, and
      long-idle retries are excluded from claims.
-   **Found:**
    - No secondary-index query on the wire (X1, a workload-A gap).
      Recommended: a small wire kind, as its own slice.
    - Checkpoint × lost standby (Q3) and blocked sync × memory (Q4)
      become blockers for Profile B failure runs if their tests
      reproduce the hazard.
-   **Next action:** WAIT for cody/Codex review of the document. Implement
    nothing (tests, X1, harness guards) and start no campaign until it
    is accepted.

### 2026-11-05 UTC --- Claude (Claude Code): baseline readiness review corrections (PR #45 review)

-   **Classification:** KEEP. Documents only.
-   **What:** cody's review of PR #45 is applied to
    `docs/EXPERIMENTAL_BASELINE.md`; the source is
    `docs/handoff/PR45_Baseline_Review.txt`.
    - **T-Q1..T-Q10 and T-H are mandatory**, with sharper pass
      conditions:
      - T-Q1: largest resend age per path; R11 is a BLOCKER if any path
        nears expiry.
      - T-Q2: no duplicate obligation.
      - T-Q3: DEGRADE blocked by durability is a Profile B BLOCKER.
      - T-Q4: resource growth measured as time series.
      - T-H: one profile checker that rejects undeclared deviations.
    - **X1 approved:** a minimal index-query wire kind.
    - **Reporting:** Profile B intervals are tagged (healthy, degraded,
      failover).
    - **Network:** RTT p50/p95/p99/max.
    - **Pilot:** N is a guard, not a confidence interval.
    - **Materiality has two paths:** 2x strong win, or a multi-dimensional
      win with thresholds fixed from the pilot.
    - **GO** inventories complexity as a cost.
    - **REFINE** is capped at two rescue rounds.
    - **Claims and work order:** the claims list is extended, and the
      11-step order is recorded.
-   **Next action:** implement the pre-baseline tests and guards, then
    X1. Blockers found are characterized and returned, not fixed.

### 2026-11-05 UTC --- Claude (Claude Code): pre-baseline readiness tests (T-Q1..T-Q5, T-Q10, T-H)

-   **Classification:** KEEP (tests, harness and instrumentation). Two
    RECONSIDER items are raised for review, not acted on: B1, B2 and B3.
-   **What:** the pre-baseline tests of `docs/EXPERIMENTAL_BASELINE.md`
    section 5, run as real processes on the development VM. Results and
    evidence: `docs/BASELINE_READINESS.md` and
    `bench/results/baseline-readiness-20261105/`.
    - **Pass:** T-Q1 (seven resend paths; the oldest resend on a failure
      path was 10.2 s), T-Q2 (lost answers across a slot move, replayed by
      the source, exact), T-Q4 (growth bounded while blocked; it drains
      at the grant), T-Q10 (5 move steps, checkpoint then restart) and T-H.
    - **BLOCKER B1 (T-Q3, matrix row 13):** a checkpoint in flight when
      the standby dies holds the main thread on durability that needs the
      standby, so DEGRADE is never asked. Reproduced 1 of 3, with a gdb
      stack. Proposed fix: the checkpoint waits for local WAL durability
      only.
    - **BLOCKER B2 (T-Q5, matrix rows 5 and 12):** after a failover, an
      old primary rejoining within `--replica-timeout-ms` is promoted by
      the witnesses while still catching up, and every acknowledged write
      is lost. Reproduced 3 of 3. Fails closed when the rejoin is later.
      Proposed fix: a promotion records the term as degraded, and the new
      primary owes SYNCED.
    - **BLOCKER B3 (T-Q5 under TSan, matrix row 12):** `stop_disk()`
      cancels the WAL catch-up reader, but the reader only stops waiting
      for queue space and goes on queuing its whole remaining range. Each
      reconnect during catch-up adds another copy: 2 GiB peak in release
      (control 283 MiB), OOM kill under TSan. Proposed fix: the reader
      stops on `cancel`.
    - **Suites:** release 26/26; ASan 26/26 and TSan (q4) after the q4
      memory criterion allowed for sanitizer shadow memory; TSan
      `q5_kill_kill` stays red until B3 is fixed.
    - **Findings:**
      - F1: retention fills to `--replica-retain-mib` per shard after a
        grant.
      - F2: section 7's 35 s resend bound fails while a primary is
        blocked by a control-plane outage; a restated bound is proposed.
-   **Instrumentation:**
    - the `RESOURCES` admin verb and the `ShardStats` gauges;
    - `net::Client` resend age;
    - `DEBUG DROP-ANSWERS` (`--debug-admin` only).

    Behaviour is unchanged when they are unused.
-   **Tests:** new ctest entries for the passing scenarios; the blocker
    scenarios run by name until their fixes.
-   **Next action:** WAIT for cody and Codex to review B1, B2, B3, F1 and F2.
    X1 (the index-query wire kind) goes ahead as its own slice. No
    blocker fix starts without review.

### 2026-11-05 UTC --- Claude (Claude Code): X1, the INDEX wire kind

-   **Classification:** KEEP (validation-enabling slice, approved as
    option (b) in `docs/EXPERIMENTAL_BASELINE.md` section 4).
-   **What:** wire kind `INDEX = 6` (`include/snc/wire.h`,
    `src/net/server.cpp`, `docs/ROUTING.md`). It calls the unchanged
    `index_lookup`, so the filters are today's: durable only, served
    slots only, not a snapshot. No index redesign and no other protocol
    change.
    - A standby answers E_STANDBY.
    - An error from any shard is answered with no IDs.
    - The sequenced flag and a non-zero `reserved` are refused.
-   **Tests:**
    - `test_net` covers bounds, refusals, a 40-byte key sent out of line,
      and equality with the in-process lookup.
    - `tests/test_index_wire.py` covers `durable` (an applied create hidden
      until its standby acknowledges it), `serving` (each account listed
      once across a slot move) and `compat` (an old server answers
      E_BAD_ARGS and keeps the connection). `compat` needs
      `SNC_OLD_BUILD`; it was run against `dea7ba5`.
    - An independent review found nothing blocking. Its test gaps and doc
      notes are addressed.
-   **Suites:** release 27/27, ASan 27/27, TSan 26/27. The TSan failure is
    `q5_kill_kill`, BLOCKER B3 (`docs/BASELINE_READINESS.md` 3b), which
    is unchanged by X1.
-   **Next action:** WAIT for cody and Codex to review B1, B2, B3, F1, F2
    and X1. No blocker fix, freeze, manifest or campaign work starts
    without review.

### 2026-11-05 UTC --- Claude (Claude Code): B3, B1, B2 blocker fixes (work order PR47_PR48_Blocker_Fix_Handoff)

-   **Classification:** REFINE (fixes inside the existing design). B2
    stays narrow: no witness state or Paxos format change, and no R08
    async policy.
-   **What:** `docs/BASELINE_READINESS.md` section 10 has the full record.
    - **B3.** A cancelled catch-up reader stops reading, allocating and
      queueing, and stops scanning (`read_stream_range` takes a stop
      predicate). Gauges are in `RESOURCES`.
    - **B3 (TSan).** The ack timeout runs only while the standby owes an
      ack for a frame it has begun to get. Neither the primary's own
      reader nor its pacing counts. This also fixes F5 (catch-up rate floor).
    - **B1.** A checkpoint waits only for local WAL durability. The client
      ack contract is unchanged.
    - **B2.** Readiness is recorded and proven: `degraded` means NOT
      READY, and only SYNCED from the current term clears it
      (`docs/SYNC_READINESS.md`).
      - Protocol additions: seed status 3 "retry", and the witness reply
        "NO not learned yet".
      - The receiver answers the handshake only once its position is
        durable.
    - **F2/R11.** The contract is stated in EXPERIMENTAL_BASELINE section
      7, and `net_bench --retry-claim-ttl-s` enforces it per run.
-   **Tests:**
    - New: `test_sync_readiness` (work-order tests 1 to 10),
      `b3_stalled_catchup`, `r11_guard`, `q5_catchup_race`, and the f19
      log order.
    - Existing tests wait for READY before killing a primary.
    - Final suites: release, ASan+UBSan and TSan each 28/28, zero
      sanitizer reports.
    - Evidence for every T-Q scenario is in
      `bench/results/blocker-fixes-20261105/rel/`.
    - An independent source review found two B2 holes, both fixed.
-   **Open:** a delayed same-term SYNCED can land after a later DEGRADE
    grant (proposed `OK v=N` and `SYNCED ... after=N`; not coded, needs
    a witness protocol change). F6: no back-pressure in degraded mode. F1
    is to be measured on the R640.
-   **Also on this branch:** cody's and Codex's future architecture vision
    v2 is filed with a review (`docs/FUTURE_ARCHITECTURE.md`). It
    authorizes nothing.
-   **Next action:** WAIT for cody and Codex to review. No freeze, no
    benchmark campaign, and none of the not-authorized items (R08 async
    auto-failover, session incarnation, S2/S3, index redesign) start
    without review.

### 2026-11-05 UTC --- Claude (Claude Code): delayed-SYNCED causal order (work order PR49_Review_Handoff)

-   **Classification:** REFINE. A request/reply protocol change inside the
    existing witness HA state: no new durable witness or Paxos format, no
    per-group state machine redesign. Paxos only gains "propose at a fresh
    version" and "report the version chosen".
-   **What:** `docs/SYNC_READINESS.md` section 7 (rule and the ten
    questions), `docs/BASELINE_READINESS.md` section 11 (record).
    - Every NOT READY (`DEGRADE`, new `NOTREADY`) is chosen at a fresh
      version and answered `OK v=N`.
    - `READY uuid term group after=N` is chosen only if the group is still
      NOT READY at exactly version N; otherwise `NO not ready since v=M`.
      `SYNCED` is refused. READY reads linearizably first.
    - The primary keeps the last NOT READY version it was answered and
      never accepts an older one.
    - `snc_witness --debug 1` adds `DEBUG HOLD/RELEASE/HELD/SKIP-COMMIT`
      for the forced races; off by default.
-   **Evidence:** `bench/results/ready-order-20261105/`: pre-fix
    characterization (READY restored over a grant, 2,000/2,000 accounts
    lost), V1 to V10 and regressions on 5afa86b, full suites.
-   **Reviews:** the first independent review found an adoption hole
    (a fresh NOT READY answering an adopted version), fixed. The second
    found a stale-read fallback, fixed, and reported F7 (liveness) and F8
    (ballots not persisted, pre-existing), not fixed.
-   **Compatibility:** new nodes with old witnesses never become READY;
    old nodes with new witnesses get DEGRADE but never READY. Fails safe
    (unavailable for failover). Upgrade witnesses with the nodes.
-   **Next action:** WAIT for cody and Codex to review. Then the final
    experimental baseline freeze review. No comparative benchmarks; none
    of R08, F6, F1, session incarnation, S2/S3 or the vision items start.

### 2026-11-05 UTC --- Claude (Claude Code): F8 Paxos ballot characterization (work order PR50_Review_Handoff)

-   **Classification:** KEEP (Paxos as built), plus a new finding F9 for
    review. No protocol or state format change. Test hooks only:
    `snc_witness --debug 1` gains `DEBUG CLOCK-OFFSET-MS`, `SET-COUNTER`,
    `NEXT-BALLOT` and `PROPOSE debug/...`, and
    `--debug-clock-offset-ms`.
-   **What:** `docs/PAXOS_BALLOTS.md` covers ballot construction,
    persistence, scope, the proof, the tests, F9 and the designs.
-   **Found:**
    - F8: a restarted witness reuses ballots (C1), but each acceptor
      promises an (instance, ballot) at most once, durably, so no second
      value is chosen (C2a, C2b, C2l). Proposed outcome A.
    - F9: an acceptor that loses its state (state file deleted or
      restored, restarted in place) lets two values be chosen in one
      instance (C4a, C4b). Proposed outcome B: exclusion E1, guards G1
      (`--new-state`) and G2 (harness).
    - The real fix for F9 is a recovering-acceptor protocol that needs
      a new durable state line. It is design only and returned before
      any format change.
-   **Evidence:** `bench/results/paxos-ballots-20261105/`.
-   **Review:** an independent review found no counterexample to the
    proof. It corrected the F9 recovery design's argument (read the
    maximum from a majority of the *other* witnesses). It reported F10
    (all-digit machine names in a state file load as `ha/0`), F11
    (duplicate `--peers` not rejected) and an ignored directory fsync
    failure. All are documented and none fixed.
-   **Next action:** WAIT for cody's and Codex's review of the F8/F9
    disposition. No freeze, no benchmarks, no format change.

### 2026-11-05 UTC --- Claude (Claude Code): witness hardening before the baseline freeze (work order PR51_Review_Handoff)

-   **Classification:** REFINE (witness start-up, configuration checks
    and persistence error handling). No protocol, wire or state-file
    format change. KEEP Paxos as built (F8 outcome A approved).
-   **What:** G1 (`snc_witness --new-state 1` for first starts only;
    missing state refused), G2 (campaign guard in `bench/profile_check.py`
    and `bench/lab/lab.py`: first-start rules, checks at campaign
    boundaries of state file, directory identity, run nonce and
    per-machine Paxos marks; a violation stops and invalidates the run;
    not a continuous monitor), F10 (legacy files only by shape; strict
    parsing; READ creates nothing), F11 (normalized unique peers, `--id`
    names this machine's own endpoint), every save step fatal including
    the directory's open and fsync (`DEBUG FAIL-PERSIST` test hook).
-   **Tests:** `tests/test_witness_hardening.py` (H1-H9, H12),
    `tests/test_profile_check.py` (H10), existing suites for H11, H13,
    H14. Every witness launch in tests and `bench/` passes
    `--new-state 1` on first start (`tests/witness_state.py`).
-   **Docs:** PAXOS_BALLOTS section 9 (dispositions, C2x assumption,
    invalid histories, backup/restore semantics, hypervisor snapshot
    warning, F9 not solved for enterprise), EXPERIMENTAL_BASELINE
    Profile B witness requirements and claims, BASELINE_READINESS
    section 12, STATUS, CLUSTER.md.
-   **Evidence:** `bench/results/witness-hardening-20261105/`.
-   **Next action:** WAIT for the FINAL EXPERIMENTAL BASELINE FREEZE
    REVIEW. No recovering-acceptor work, no benchmarks, no freeze.

### 2026-11-05 UTC --- Claude (Claude Code): PR #52 review corrections (work order PR52_Review_Handoff)

-   **Classification:** REFINE (campaign harness and tests only). No
    production code change.
-   **What:**
    - G2 now checks every witness's state at the lab's campaign
      boundaries: before each fault, after each heal, after each load
      phase, before the final check, and at the end. Each check advances
      the recorded marks.
    - A violation stops the run at that boundary and invalidates it.
    - It is documented as a point check, not a continuous monitor.
-   **Tests:** `tests/test_lab_witness_guard.py` (loopback Profile B p3:
    clean, and a violation that stops the run before its fault), and
    `witness_state_boundaries` in `test_profile_check`.
-   **Found:**
    - Old test directories in `/tmp` filled the disk during a full suite,
      and b3 failed. `test_transfer`'s crash test leaked about 250 MB a
      run; it now cleans up.
    - b3 now waits for READY before its failover.
-   **Evidence:** a clean full Release run, 32 / 32, with
    `SNC_OLD_BUILD` set correctly from the start
    (`bench/results/witness-hardening-20261105/ctest-release-clean.log`);
    the earlier runs are kept in `history/`.
-   **Next action:** WAIT for the FINAL EXPERIMENTAL BASELINE FREEZE
    REVIEW. No benchmarks, no freeze.

### 2026-11-06 UTC --- Claude (Claude Code): campaign preparation, step 1 (work order PR53_Review_Handoff)

-   **Classification:** KEEP. Docs and benchmark tooling only.
-   **What:**
    - Status documents reconciled: PRs #49 to #53 approved; the
      correctness gate is clear; the full Experimental Baseline is not
      frozen.
    - `bench/manifest.sh` now records every item of the work order's
      manifest list: NUMA memory, huge pages, frequency and idle
      states, kernel knobs, BIOS and DIMMs (root), per-disk write
      cache and scheduler, `nvme list`, RSS, channels, IRQ affinity,
      the build environment, and a topology section filled in by hand.
    - `docs/CAMPAIGN_PREP.md` holds the R640 manifest procedure, the
      first-wave gap inventory (G1 to G13), the minimal plan CP-1 and
      decision D1 (SpacetimeDB in the first wave or not).
-   **Not done:** the main R640's manifest. It must be measured on the
    host, which this environment cannot reach; cody runs the script.
-   **Next action:** WAIT for the R640 manifest, the D1 decision and
    authorization of CP-1. No pilot, no comparative benchmarks.

### 2026-11-06 UTC --- Claude (Claude Code): campaign plan corrections (work order PR54_Review_Handoff)

-   **Classification:** KEEP. Documentation only.
-   **What:** `docs/CAMPAIGN_PREP.md` corrected:
    - The pilot is SNC-only; no competitor numbers come before
      `CRITERIA.md`.
    - CP-1 is split into CP-1A (the SNC pilot harness) and CP-1B (the
      comparative harnesses, built after the pilot).
    - SpacetimeDB stays in workload A's comparative set. Its harness is
      required before `CRITERIA.md`, not before the pilot.
    - Added: resource metric boundaries, NUMA-aware allocation, the
      Redis index decision (A, B or C) and a count-only complexity
      inventory.
-   **Open point for review:** EXPERIMENTAL_BASELINE 10.1 computes N
    from both systems' pilot CVs. With an SNC-only pilot, `CRITERIA.md`
    must pre-register how a competitor's CV enters N (proposal in
    CAMPAIGN_PREP section 2).
-   **Next action:** STOP until the R640 is available for its untouched
    manifest. CP-1A is not authorized yet; no pilot, no comparative
    benchmarks.

### 2026-11-06 UTC --- Claude (Claude Code): N and p99 methodology reconciled (work order PR55_Review_Handoff)

-   **Classification:** REFINE (documentation only).
-   **What:**
    - EXPERIMENTAL_BASELINE 10.1 and 10.2, and CAMPAIGN_PREP, now
      agree: the pilot is SNC-only.
    - N = max(3 × max(CV_throughput_SNC, CV_p99_SNC), N_MIN).
    - Competitor noise is governed by a pre-registered V_MAX: a noisy
      cell is invalid and is rerun, and N never moves.
    - The p99 objective comes from an SNC-only load sweep, by a knee
      rule declared before the sweep.
    - Every final value is set in `CRITERIA.md` before any competitor
      run. No value was chosen.
-   **Next action:** STOP until the R640 is booted and its untouched
    manifest captured. No code, no CP-1A, no pilot.

### 2026-11-06 UTC --- Claude (Claude Code): PR #56 review filed (handoff/PR56_Review_Handoff.txt)

-   **Classification:** REFINE (wording only).
-   **What:** PR #56 approved.
    - A competitor CV at or below V_MAX now reads "the variance criterion
      is satisfied", not "the cell is valid". Other invalidity reasons
      are listed.
    - The knee rule must be an exact algorithm, defined before the R640
      sweep.
-   **Next action:** STOP until the R640 untouched manifest. Then run
    the manifest as root before any tuning, fill the network topology,
    review the allocation, and only then is CP-1A authorized.

### 2026-11-06 UTC --- Claude (Claude Code): main R640 untouched manifest and topology review

-   **Classification:** KEEP (evidence). The allocation is PROPOSED only.
-   **What:**
    - `bench/manifests/r640-main-20261106.txt` was captured on the host
      by a local Claude Code session at 58c638f, before any tuning, and
      relayed by cody.
    - docs/R640_TOPOLOGY.md records what the host is: 2 × Gold 6150,
      SMT on, even/odd NUMA split, 320 GB (10 × 32 GB DDR4-2400), no
      NVMe. Data sits on the BOSS SATA card with the OS. The NICs are
      X550 10GBASE-T, but eno1 is linked at 1 GbE on a shared LAN.
      There is no OS cpufreq driver (the BIOS controls frequency).
    - It also lists the gaps R-G1 to R-G4, a proposed node-0 pilot
      allocation, and decisions for cody (storage, BIOS profile,
      network).
-   **Next action:** review the allocation and the decisions. CP-1A is
    NOT authorized.

### 2026-11-06 UTC --- Claude (Claude Code): R640 manifest b (data SSD, 10 GbE)

-   **Classification:** KEEP (evidence).
-   **What:**
    - cody added a dedicated Samsung 3.84 TB 12 Gb/s SAS SSD on the
      SAS3008 HBA (node 0). It is ext4 with default options at
      /srv/snc-data, WCE=1, fua=1.
    - eno1 is now on a 10 GbE switch and links at 10 Gb/s.
    - `bench/manifests/r640-main-20261106b.txt` was re-captured, with no
      tuning. R-G4 is closed: all storage and NIC controllers are on
      node 0. R640_TOPOLOGY's storage decision is settled.
-   **Next action:** review the allocation. Open gaps: R-G1 (BIOS
    profile), R-G2 (DIMM slots). The pilot stays loopback-only (one
    host). CP-1A is NOT authorized.


### 2026-11-06 UTC --- Claude (Claude Code): CP-1A corrected per the PR #61 review

-   **Classification:** REFINE (benchmark tooling and pilot method);
    KEEP (manifest c, storage).
-   **What:** review filed as `docs/handoff/PR61_Review_Handoff.txt`. On PR #61's branch:
    - `net_bench --rate R` is the open loop (`bench/rate_schedule.h`):
      - an exact periodic schedule per thread;
      - latency from the intended send time;
      - owed work waits for a slot and is never dropped;
      - it reports offered, achieved, backlog, lateness and drain.
    - `--mix` gives exact shares of total ops. The draft's nested flags
      had given read 59.85%, deposit 25.65%, transfer 9.50% and index
      5.00%.
    - The load resends a refused create under the same email number.
    - Each kind's latency and the total are reported. The histogram's
      bounds are documented.
    - `bench/pilot.py` is rewritten around `bench/pilot_plan.json`:
      calibration, duration check, the open-loop grid, the exact sustained
      / peak / objective / knee rule, fixed and capacity reps, and the
      shard sweep.
    - The allocations are explicit: PILOT-L is the baseline (all node 0,
      disjoint cores), PILOT-X is cross-socket.
    - Loopback RX and TX are reported apart. Memory is measured after
      settling (RSS and PSS); the peak is separate.
    - A real run refuses a dirty tree, a missing manifest, a governor
      other than performance, or numa_balancing other than 0.
    - `docs/PILOT_PLAN.md` holds the exact plan (PROPOSED).
    - The stopped R640 run is renamed
      `bench/results/INVALID-pilot-r640-20261106-stopped/`.
    - `manifest.sh` prints one line per DIMM slot.
-   **Evidence:**
    - `tests/test_rate_schedule.cpp` checks the schedule arithmetic.
    - `tests/test_net_bench_rate.py` stops the server for 400 ms: open
      loop p99 ~370 ms, closed loop at depth 1 p99 ~65 µs. It also covers
      owed work across the window's end and the undrained case.
    - `tests/test_pilot.py` pins the rule's boundaries.
    - A `--quick` pilot ran end to end on the dev VM (not evidence).
    - Suite logs are in `bench/results/cp1a-devvm/`.
-   **Next action:** the R640 sets governor=performance and captures
    manifest d. cody/Codex review the plan's PROPOSED values (grid, f,
    windows, reps, CV_thr source, total vs per-kind p99). The real pilot
    is NOT authorized.

### 2026-11-06 UTC --- Claude (Claude Code): R640 manifest d

-   **Classification:** KEEP (evidence).
-   **What:** the R640 session set the governor to `performance` and
    captured `bench/manifests/r640-main-20261106d.txt` at 5bcaca2. It
    ran nothing else.
    - All 72 CPUs show `performance`.
    - R-G2 is closed: A1-A5 and B1-B5 are populated, so 5 of 6
      channels per socket (inferred from the slot layout).
    - `numa_balancing` read 1, most likely after a reboot (inferred). The
      runner refuses unless it is 0.
    - R640_TOPOLOGY section 2c records all of this.
-   **Next action:** manifest d ACCEPTED (handoff/PR61_Addendum_ManifestD.txt); its SHA-256 is now
    in pilot_plan.json. Then review PILOT_PLAN. The real pilot is NOT
    authorized.

### 2026-11-06 UTC --- Claude (Claude Code): PR #61 current-head review, C1-C3

-   **Classification:** REFINE (pilot method; review corrections only).
-   **What:** the review is filed as `docs/handoff/PR61_Final_Review_Handoff.txt`.
    It approves the corrected CP-1A, f = 0.70, the grid, the windows,
    the CV sources, manifest d and the evidence. Corrections:
    - **C1:** `net_bench` reports `scheduled_in_window`, the ops due in
      the measured window. The 1% backlog limit is now a share of that,
      not of warm-up plus window.
    - **C2:** total-operation p99 is the primary objective. Per-kind
      p99/p99.9 are diagnostics (PILOT_PLAN, pilot_plan.json).
    - **C3:** a `client_limited_suspect` boundary point (the lowest
      unsustained one) makes the sweep INVALID and aborts the pilot. Above
      the boundary the flag is diagnostic only.
-   **Evidence:** test_pilot (both C3 cases, R_1, errors, the 1 ms edge,
    the C1 boundary) and test_net_bench_rate (`scheduled_in_window`).
    Release, ASan+UBSan and TSan logs are in `bench/results/cp1a-devvm/`.
-   **Next action:** PR #61 may merge once clean. Merging does NOT
    authorize the pilot. The next review is GO or not for the real
    SNC-only R640 pilot.

### 2026-11-07 UTC --- Claude (Claude Code): CP-1A R640 pilot abort, for review

-   **Classification:** KEEP (evidence); no code change.
-   **What:** the real SNC-only R640 pilot ran and aborted under the
    approved rule (S = R_1 = 218,323; R_2 = 436,646 refused 3/3). The
    R640 diagnosis (branches `r640-pilot-cp1a`, `r640-diag-telemetry`,
    not merged) ties the refusals to the checkpoint's unpaced `fdatasync`
    on the WAL's SSD. The telemetry proof stopped on G0/G2. Summary and
    questions: `docs/handoff/CP1A_Pilot_Abort_For_Review.md`.
-   **Next action:** Codex review (step 1, G0/G2, causal cells,
    classification, telemetry branch). No R640 run until then.

### 2026-11-07 UTC --- Claude (Claude Code): PR #62 review filed

-   **Classification:** REFINE (diagnostic method); no code change.
-   **What:** Codex's review is `docs/handoff/PR62_Codex_Review.txt`.
    - Step 1 (2,183,233 w30, `--ids` on `/dev/shm`, 3 reps) approved.
    - G0 drops its zero-refusal clause; G2 becomes a refusal-fraction
      tolerance against B (median +0.01%, any rep at most max(B) + 0.02%).
      Both must be committed before new proof data. G1/G3/G4 unchanged.
    - Causal cells only after step 1 is resolved and revised G0-G4 pass.
    - Mechanism is strongly supported. Two design-gap candidates stay open:
      read admission coupled to durability backpressure, and an unpaced
      checkpoint burst on the WAL's device. Do not fix yet; do not raise
      kEmitBacklog.
    - `r640-diag-telemetry` stays a diagnostic branch, off main.
-   **Next action:** step 1 on the R640, then follow the review's order.
    Return before any SNC optimization or full CP-1A rerun.

### 2026-11-07 UTC --- Claude (Claude Code): step 1 result, benchmark scratch isolation

-   **Classification:** REFINE (benchmark harness; BENCHMARK DEFECT fixed).
-   **What:** R640 step 1 (preregistered at 7977258, result 2a79e80 on
    `r640-diag-telemetry`): with `--ids` on `/dev/shm`, 3 of 3 runs at
    2,183,233 w30 had 0 refusals, `late_over_1ms` 0 and no storage event.
    Under Codex's rule that is ELIMINATED, so a BENCHMARK DEFECT: the
    pilot wrote the 80 MB ids file buffered onto the data SSD just before
    each run. Caveat: the 3 reps ran back to back, while the old B-w30 reps
    each followed a closed-loop rep.
    - `bench/pilot.py` now needs `--scratch DIR` for a real pilot and
      refuses unless scratch and out are on no physical disk of the data
      directory (partitions, dm/md members, tmpfs via swap; unknown is
      refused). It records the paths and disks.
    - `tests/test_pilot.py`: a fake sysfs covers partitions, dm, tmpfs
      with and without swap, btrfs, loop and missing devices.
    - PILOT_PLAN section 8 states the rule as PROPOSED.
-   **Evidence:** test_pilot passes; a `--quick` run recorded scratch on
    memory and out sharing the data disk (dev VM); a real-mode run refused
    with both isolation problems listed.
-   **Next action:** Codex reviews the fix and the preregistration of the
    corrected harness (order step 2). The B/T proof driver (`diag2.py`, on
    the R640 branch) must apply the same rule before the proof reruns.
    No R640 run until then.

### 2026-11-07 UTC --- Claude (Claude Code): corrected diagnostic harness frozen for review

-   **Classification:** REFINE (benchmark and diagnostic harness).
-   **What:** per `docs/handoff/PR64_Reconciliation_Review.txt`
    (PR #63 approved, PR #64 accepted, benchmark defect confirmed):
    - PILOT_PLAN section 8: scratch isolation is APPROVED and preregistered.
    - main was merged INTO `r640-diag-telemetry` (the branch itself stays
      off main), which gained
      `bench/results/diag3-r640-20261107-corrected/`: `diag3.py` (both arms
      use one isolated `--scratch`; B and T differ only by telemetry),
      PREREG.md (G0 without the zero-refusal clause, plus identity; G2
      refusal-fraction tolerance; G1/G3/G4 unchanged; causal cells only if
      all pass), `test_diag3.py`, VALIDATION.md.
    - The original pilot and the diag2 proof are labelled historical.
-   **Evidence:** test_pilot and test_diag3 pass; quick-run isolation
    metadata and fail-closed refusals are logged (diag3 `validation/`).
    No production C++ change; no R640 load.
-   **Frozen:** `r640-diag-telemetry` at 69d612fa9b4b4ba697575bd001df5b340da22993.
-   **Next action:** review of the frozen harness. Then the corrected B/T
    proof; causal cells follow only if G0-G4 pass. No full pilot,
    competitors, Profile C or engine optimization.

### 2026-11-07 UTC --- Claude (Claude Code): corrected proof and causal cells, for review

-   **Classification:** KEEP (evidence); engine design gap PROPOSED.
-   **What:** Codex gave GO for the corrected B/T proof from 69d612f. The
    R640 ran it once (evidence c88cb70 on `r640-diag-telemetry`; report
    and post-hoc phase analysis at c9537dd,
    `bench/results/diag3-r640-20261107-corrected/CAUSAL_REPORT.md`).
    - G0-G4 pass. With scratch isolated, the 2,183,233 w30 cell has 0
      refusals and 0 late ops in both arms. B closed median 4,338,624.
    - Causal cells (T): 436,646 with a checkpoint refused in 3/3 reps
      (2,267-9,455), all during the checkpoint's ~1.2 s fdatasync (WAL
      await 0.05 -> ~12 ms). Without a checkpoint: 0 refusals and 0 late
      ops in 3/3. At 2,183,233 the walk refuses too. No refusal outside
      a checkpoint.
    - Inferred: a clean CP-1A rerun on this engine would again put S at
      R_1.
-   **Next action:** review the report and the classification (Claude
    proposes a REFINE design gap: an unpaced checkpoint, with reads
    refused by the EXEC gate). Return before any engine optimization or
    pilot rerun.

### 2026-11-07 UTC --- Claude (Claude Code): checkpoint/backpressure design, for review

-   **Classification:** REFINE (design only; no code).
-   **What:** `docs/handoff/PR66_Checkpoint_Design_Review.txt` accepted the
    causal proof and classified checkpoint-induced refusal as an ENGINE
    DESIGN GAP. `docs/CHECKPOINT_BACKPRESSURE_DESIGN.md` answers it:
    as-built snapshot/recovery semantics and invariants I1-I5; both
    measured bottlenecks; options A-F compared; preferred A + B1 + C2 + D
    (E switchable, B2 later, F deferred); proof sketch; resource bounds
    (two are unbounded today: `waiters_`, WAL active buffer); adaptive
    AIMD pacing on SNC signals; tests T1-T13; R640 regression; slices
    S0-S6 with switches.
-   **Next action:** design review. No engine implementation, CP-1A
    rerun, competitors or Profile C before it.


### 2026-11-07 UTC --- Claude (Claude Code): checkpoint design revision (DESIGN-R), for review

-   **Classification:** REFINE (design only; no code).
-   **What:** `docs/handoff/PR67_Design_Review.txt` accepted the PR #67
    design as direction with required corrections.
    `docs/CHECKPOINT_BACKPRESSURE_DESIGN.md` revision 2 applies them:
    I1-I5 become the checkpoint correctness contract CC-1..CC-5 with test
    anchors; C2 withdrawn as the chosen mechanism (C1/C2/C3 compared,
    choice at S3-D); numeric budgets and thresholds marked HYPOTHESIS;
    reserve-before-mutate rule traced through `run_exec`; scheduling
    priority mapped onto the as-built loop; controller cut to two driving
    signals with hysteresis and deterministic `step()`; target completion
    time separate from hard maximum age; HEALTH/STATS fields; revised
    R640 bar; tests T14-T18; S0 scope.
-   **Correction:** revision 1 said the WAL is not `O_DIRECT`. Wrong:
    `EngineConfig::wal_direct` defaults true (`snc.h:309`); the
    `false` at `snc.h:202` is a STATS field. The WAL is `O_DIRECT` +
    `RWF_DSYNC` unless the filesystem refuses. R640 evidence does not
    record it; S0 adds it to STATS.
-   **Next action:** DESIGN-R review, then S0 only. No S1-S5, R640 load,
    CP-1A, competitors or Profile C.

### 2026-11-07 UTC --- Claude (Claude Code): S0 observability, for review

-   **Classification:** KEEP (observability only; no behaviour change).
-   **What:** `docs/handoff/PR68_DesignR_Review.txt` approved DESIGN-R and
    authorized S0 only. Added per-shard published gauges
    (`include/snc/gauges.h`: seqlock block written by the shard thread at
    most every 50 µs; readers never submit shard tasks), node checkpoint
    gauges, refusal-cause counters (`refused_followup`, `refused_ring`;
    waiter and WAL-buffer causes stay 0 until S1), waiter, emit and WAL
    buffer current and peak values, actual `wal_direct`, WAL flush EWMA,
    checkpoint phase, durations and bytes, and committed start LSN. These
    are exposed through the new inline admin verb `GAUGES [shard]` and new
    HEALTH keys appended at the end. CC-1..CC-5 were added to
    `docs/CORE_CONTRACTS.md` section 13A. Field semantics are in
    `docs/CHECKPOINT_BACKPRESSURE_DESIGN.md` 11.1.
-   **Evidence:**
    - `test_gauges` (S0-T1..T7) and `test_gauges_admin.py` (S0-T8) pass.
    - Suites, as run (corrected wording per the PR #69 review):
      - Release: first full run 36/37; the fixed `test_gauges` passed
        when rerun on its own.
      - ASan+UBSan: one clean full run, 37/37.
      - TSan: full `-j2` run 34/37 with 0 reports; the three HA timing
        tests then passed one at a time.
      - These are not clean first-pass 37/37 runs. The clean final
        validation is S0.1's (`bench/results/s01-validation-devvm-20261107/`).
      - Raw history: `bench/results/s0-overhead-devvm-20261107/`.
    - The independent review found no behaviour change; three findings
      were fixed.
    - The dev-VM overhead check shows no perturbation beyond about ±7%
      noise.
    - The R640 was not used.
-   **Next action:** S0 review. Do not start S1 automatically.

### 2026-11-07 UTC --- Claude (Claude Code): S0.1 seqlock memory order, for review

-   **Classification:** KEEP (the S0 architecture) / REFINE (the
    publication memory order). Narrow fix only: the field list, publish
    cadence, budgets, checkpoint behaviour and controller are unchanged,
    there is no performance tuning, and the R640 was not used.
-   **What:** `docs/handoff/PR69_S0_Review.txt` approved S0 and blocked
    on the seqlock. `ShardGauges` in `include/snc/gauges.h` now uses the
    conventional acquire/release pattern:
    - Writer: odd sequence (release), field stores (release), even
      sequence (release).
    - Reader: first sequence (acquire), retry if odd, field loads
      (acquire), second sequence (acquire); accept only if the two match.
    - The contract and a step-by-step proof are in the header and in
      `docs/CHECKPOINT_BACKPRESSURE_DESIGN.md` 11.1. No `seq_cst`.
    - The S0 evidence wording was corrected in this log's S0 entry and in
      `bench/results/s0-overhead-devvm-20261107/README.md`.
-   **Evidence** (`bench/results/s01-validation-devvm-20261107/`, final
    code 1be6d4a, each a single complete serial `ctest -j1` run):
    - Release: 37/37.
    - ASan+UBSan: 37/37, 0 reports.
    - TSan: 37/37, 0 reports, serial from the start.
    - TSan `test_gauges` alone: T7 has 0 torn snapshots.
    - Independent review of the memory-order contract: APPROVE. Its
      comment-wording findings were applied.
    - Two earlier runs failed and are kept in the raw history: Release
      `-j2` (`test_lab_witness_guard`) and ASan run 1 (`test_ready_order`).
      Both are pre-existing harness races, traced in that README, with
      proposed patches. Neither is fixed here.
-   **Next action:** S0.1 review. S1 is not authorized. No R640, CP-1A or
    competitors.

### 2026-11-07 UTC --- Claude (Claude Code): HA test-harness race fixes, for review

-   **Classification:** KEEP (test-only; no engine, server or witness
    change).
-   **What:** `docs/handoff/PR70_S01_Review.txt` approved S0.1 (S0 is
    complete) and required the two known harness races fixed before S1.
    - `bench/lab/lab.py`: p3 now uses `Lab.wait_primary` (bounded, exactly
      one claimant, `None`-safe, raises with the last roles) instead of
      one `primary()` sample.
    - `tests/test_ready_order.py`: c2 waits (bounded, 30 s) for the new
      process's first READY line after READY is chosen. The grounding rule
      is unchanged and self-tested.
    - `test_lab_witness_guard` gains a deterministic `primary` case.
-   **Evidence** (`bench/results/harness-races-devvm-20261107/`):
    - Each test passes repeatedly: Release ×10, ASan+UBSan ×5, TSan ×5,
      with 0 sanitizer reports.
    - 3 stressed parallel rounds with CPU burners pass.
    - Both races are reproduced deterministically and handled.
    - c2 still fails when its READY line is absent or stale.
    - The full Release suite (`ctest -j1`) passes 37/37.
-   **Next action:** review. S1 design planning may proceed; S1 behaviour
    waits for this review. No R640, CP-1A, competitors or Profile C.

### 2026-11-07 UTC --- Claude (Claude Code): S1 resource-specific admission, for review

-   **Classification:** REFINE (admission). The checkpoint, recovery, WAL
    format and scheduler loop order are unchanged, and so are
    `kEmitBacklog` = 1024 and `E_OVERLOADED`. CC-1..CC-5 are not changed.
-   **What:** `docs/handoff/PR71_Harness_Review.txt` authorized S1.
    `docs/S1_ADMISSION.md` has the admission matrix, the
    reserve-before-mutate proof (R1-R6), the budget derivation, the drain
    argument and the known limits.
    - Owner-local READs that need no waiter skip the follow-up gate.
      Forwarded READs keep it.
    - Creates and deletes are now gated (before S1 they were not).
    - Client mutations, creates and deletes reserve after validation and
      before the first change. The WAL check is the object, plus the
      local peer, plus the session's worst case. The waiter check
      follows it.
    - The budgets are 32 MiB of waiters and 30 MiB of WAL buffer per
      shard. They are provisional, to be revisited before S6.
    - Follow-ups, standby apply, recovery, migration and session expiry
      are never refused.
    - `refused_waiter` and `refused_wal_buffer` now count.
    - `--admission legacy` restores the old gate.
-   **Tests:** `test_s1_admission` A1-A9. The required section-12 items
    are mapped in `docs/S1_ADMISSION.md` section 6.
-   **Review:** two independent source reviews.
    - The first found two major issues (gated session expiry, a vacuous
      A6) and several minor ones. All were fixed.
    - The second APPROVED. Its minor findings are recorded in
      `docs/S1_ADMISSION.md` sections 9 and 10, notably a sub-size-class
      reservation shortfall to fix before S6.
-   **Evidence** (`bench/results/s1-validation-devvm-20261107/`):
    - Release 38/38, ASan+UBSan 38/38 and TSan 38/38, each a complete
      serial run with 0 sanitizer reports.
    - One earlier ASan run was 37/38: `test_baseline_ha` `q4_normal`
      read 270 held answers in its single end sample, against a window
      of 256. It is analysed there; a harness change is proposed but not
      made.
-   **Also filed:** `docs/STATE_NATIVE_COMPUTING_LINEAGE.md`, research
    only. It authorizes nothing.
-   **Next action:** review. No S2, R640 load, CP-1A, competitors or
    Profile C.

### 2026-11-07 UTC --- Claude (Claude Code): S1.1 corrections, for review

-   **Classification:** REFINE (admission). Loop order, checkpoint,
    recovery, WAL format, `kEmitBacklog` = 1024, `E_OVERLOADED` and
    CC-1..CC-5 are unchanged. No protocol field changed.
-   **What:** `docs/handoff/PR72_S1_Review.txt` blockers 1-5, detailed in
    `docs/S1_1_CORRECTIONS.md`.
    - Reservation: option B. `type.max_size` is now a hard cap at
      resize. Before, a full-inbox account could grow past max_size
      within its allocator capacity and the next restart aborted in
      install; that was a real recovery bug, now fixed.
    - Remote reads: a per-origin pending budget (refused before a slot
      exists, `refused_pending`) and owner-side admission of every
      answer-wait not already reserved (`refused_waiter`). Global bound
      in section 2; no deadlock (answers never wait on the origin).
    - Non-refusable follow-up WAL growth is not finitely bounded by the
      client budget. A15 measures 1.6x the budget with two senders; the
      next bound (follow-up intake backpressure) needs a loop change and
      is named for a later slice, not built.
    - A6 tightened to exact counts; q4 uses a preregistered gauge-based
      drain rule with a synthetic self-test (`h1_measurement`).
    - Defaults provisional; 1 GB/s labelled hypothetical.
-   **Tests:** A10-A15 new, A6 rewritten, H1 in ctest. Negative checks
    (cap reverted, owner check removed, pending budget removed) fail as
    expected; logs in the evidence dir.
-   **Review:** one independent source review, APPROVE. Its medium
    finding (drain progress summed over shards) and three low ones were
    fixed before the headline runs; the rest are documented.
-   **Evidence:** `bench/results/s11-validation-devvm-20261107/`.
-   **Next action:** review. No S2, R640 load, CP-1A or competitors.

### 2026-11-07 UTC --- Claude (Claude Code): S1.2 replay waiters, for review

-   **Classification:** REFINE (admission). Loop order, checkpoint,
    recovery, WAL format, wire format (no new field or status),
    `kEmitBacklog` = 1024 and CC-1..CC-5 are unchanged.
-   **What:** `docs/handoff/PR73_S11_Review.txt`; details in
    `docs/S1_2_REPLAY.md`.
    - `replay_if_seen` no longer exempts replays. Every replay answer
      passes `admit_answer_wait`. With no waiter room, an undurable
      replay is `E_OVERLOADED` with `replayed` set (`refused_waiter`,
      plus the new `refused_replay`). Nothing is re-applied.
    - **Client contract change:** a plain `E_OVERLOADED` for a duplicate
      would double-apply with the shipped callers, which reissue under a
      new sequence. `net::Client` therefore resends `E_OVERLOADED` +
      `kRespReplayed` with the same sequence, with backoff, and never
      hands it over. A refusal lasting past the request timeout fails
      over. `docs/RETRIES.md` records the rule. cody chose this
      option (2026-11-07).
    - `waiter_reserved` has one meaning; every assignment is audited.
    - Follow-up intake backpressure is recorded as a required pre-S6
      slice.
-   **Tests:** A16-A21. Negative checks: the exemption restored fails
    A16/A18/A20/A21; the client retry disabled fails A21.
-   **Review:** one independent source review, APPROVE (server proven).
    Its client liveness findings were fixed before the headline runs.
-   **Evidence:** `bench/results/s12-validation-devvm-20261107/`.
-   **Next action:** review. No S2, R640 load, CP-1A or competitors.

### 2026-11-08 UTC --- Claude (Claude Code): S2 paced checkpoint walk, for review

-   **Classification:** REFINE (checkpoint scheduling). CC-1..CC-5
    unchanged (mapping in `docs/S2_PACING.md` section 6). Loop order,
    begin snapshot, writeback, seal, commit, reclaim, recovery, WAL and
    wire formats, admission and `kEmitBacklog` = 1024 are unchanged.
-   **What:** `docs/handoff/PR74_S12_Review.txt` (S1 approved and complete;
    S2 authorized, walk pacing only). Details in `docs/S2_PACING.md`.
    - The walk is time-budgeted per loop iteration: batches of 16 IDs,
      the clock read after each, at least one batch per iteration.
      `--ckpt-pacing off` restores 256 IDs per iteration.
    - A pure controller (`src/core/ckpt_pacer.h`) sets the budget within
      [floor, ceiling] from the WAL flush EWMA against its baseline and
      the follow-up backlog, with hysteresis, and catch-up toward a
      target. It reports past-target, warn and degraded against a hard
      maximum age, without abandoning or committing early.
    - 17 gauges; HEALTH `ckpt_state`, `ckpt_past_target`, `ckpt_catchup`.
    - Defaults are provisional hypotheses. The walk budgets come from a
      dev-VM measurement (0.6-0.8 us per ID); the target and maximum age
      are placeholders until campaign data.
-   **Not done (by the work order):** loop reordering (DESIGN-R 6.3 item 4
    deferred), the writeback window (S3), sync tokens (S4), follow-up
    intake backpressure (pre-S6).
-   **Tests:** P1-P8 (`tests/test_s2_pacing.cpp`).
-   **Evidence:** `bench/results/s2-validation-devvm-20261108/`.
-   **Next action:** review. No S3-D, R640 load, CP-1A or competitors.

### 2026-11-08 UTC --- Claude (Claude Code): S3-D writeback mechanism, for review

-   **Classification:** REFINE (checkpoint I/O), design only. No engine
    code changed.
-   **What:** `docs/handoff/PR75_S2_Review.txt` (S2 approved and complete;
    S3-D authorized). `docs/S3D_WRITEBACK.md` proposes C3: buffered part
    writes with `RWF_DSYNC` per 1 MiB chunk, a window W of chunks in
    flight that back-pressures the walk, and the final `fdatasync` kept.
    C2 (`O_DIRECT`) is the named fallback if the R640 characterization
    shows C3's per-chunk syncs hurt the WAL; C1 is rejected.
    - Dev-VM bench (`bench/ckpt_writeback_char.cpp`): the legacy final
      sync stalls the WAL (p50 0.1-0.6 s for 0.4-1.2 s); all three
      candidates keep dirty bytes at a few MiB and the final sync at about
      a millisecond; during the paced write, C3 had the steadiest WAL p99
      (1.4-2.0 ms over 9 runs; C1 1.5-40, C2 2.6-177).
    - Values (W, chunk size) stay hypotheses.
-   **Evidence:** `bench/results/s3d-devvm-20261108/` (51 runs, 0 failed).
-   **Next action:** review. No S3 implementation, R640 load, CP-1A or
    competitors.

### 2026-11-08 UTC --- Claude (Claude Code): S3 bounded checkpoint writeback (C3), for review

-   **Classification:** REFINE (checkpoint I/O). CC-1..CC-5 unchanged
    (code-level mapping in `docs/S3_WRITEBACK.md` section 7). Part format,
    recovery, WAL, commit order, admission and `kEmitBacklog` unchanged.
-   **What:** `docs/handoff/PR76_S3D_Review.txt` (C3 approved with
    conditions). Part chunks are written with `RWF_DSYNC`; at most W
    (`--ckpt-window`, default 4, a hypothesis) in flight per shard; a full
    window stops the walk; each write owns its buffer and frees it on its
    own completion; the last chunk keeps the walk in WALK until submitted;
    short writes are fatal; synchronous-fallback writes are counted
    (`sri_write` returns whether it queued). Final `fdatasync` kept.
    `--ckpt-io legacy` restores the pre-S3 I/O. 17 gauges; HEALTH
    `ckpt_io`, `ckpt_sync_writes`.
-   **Not done (by the work order):** S4, C2, follow-up intake
    backpressure, B2, R640 load.
-   **Tests:** T1-T11, T13 (`tests/test_s3_writeback.cpp`); T12 = the
    suite (dsync default) and the suite under `SNC_CKPT_IO=legacy`.
-   **Evidence:** `bench/results/s3-validation-devvm-20261108/`.
-   **Next action:** review. No S4, R640 load, CP-1A or competitors.

### 2026-11-08 UTC --- Claude (Claude Code): S3.1 engine lifecycle under checkpoint I/O, for review

-   **Classification:** REFINE (engine lifecycle). CC-1..CC-5, part
    format, recovery, WAL, admission and `kEmitBacklog` unchanged.
-   **What:** `docs/handoff/PR77_S3_Review.txt` (S3 core approved; teardown
    use-after-free a blocker). Traced: the use-after-free was the static
    `EngineState` freed at process exit under live shard threads; shard
    teardown already waited for checkpoint I/O; `stop()` during
    `checkpoint()` abandoned the waiter. Fix: `checkpoint()` holds a
    lifecycle lock that `stop()` takes first (checkpoint finishes, then
    stop); the Engine owns its state. Test hook for the final sync.
-   **Tests:** S3-T14..T18 (`tests/test_s3_writeback.cpp`); five negative
    mutations including the runtime drain.
-   **Evidence:** `bench/results/s31-validation-devvm-20261108/`;
    `docs/S3_WRITEBACK.md` section 10.
-   **Open:** other Engine entry points that submit to shards are not
    serialized with `stop()` (out of S3.1 scope, for review).
-   **Next action:** review. No S4, R640 load, CP-1A, competitors or
    follow-up intake slice.

### 2026-11-08 UTC --- Claude (Claude Code): S3.2 Engine lifecycle gate, for review

-   **Classification:** REFINE (engine lifecycle). Checkpoint semantics,
    persistence format, admission, placement semantics and `kEmitBacklog`
    unchanged; no S4, no follow-up intake.
-   **What:** `docs/handoff/PR78_S31_Review.txt` (S3.1 approved; every other
    shard-submitting Engine method could race `stop()`). One counting
    permit (`Engine::Op`) taken by each category-2 method; `stop()` moves to
    STOPPING, admits nothing new and waits for the count to reach zero;
    explicit states CONSTRUCTED, STARTING, RUNNING, STOPPING, STOPPED,
    FAILED; restart refused; nesting tracked per thread without recursive
    locks; `require_op()` aborts on any shard submission outside a permit.
-   **Review:** an independent read-only review found 9 items; 5 fixed
    (FAILED state, cross-engine nesting, stop from a shard thread, the
    negative mutation's catch reason, L3's sleep), the rest accepted or
    left for the reviewer (`runtime()` stays ungated; a pre-existing
    `cfg_.standby` race in promotion). Table: `docs/ENGINE_LIFECYCLE.md`
    section 8.
-   **Tests:** L1-L11 (`tests/test_lifecycle.cpp`); eight negative
    mutations.
-   **Evidence:** `bench/results/s32-validation-devvm-20261108/`.
-   **Next action:** review. Decision needed: gate `runtime()` or accept
    the exemption. No S4, R640 load, CP-1A, competitors or follow-up
    intake slice.

### 2026-11-08 UTC --- Claude (Claude Code): S3.3 data-plane lease and durable control, for review

-   **Classification:** REFINE (engine lifecycle and control state).
    Checkpoint and promotion steps, superblock format, seed protocol,
    admission, placement semantics and `kEmitBacklog` unchanged.
-   **What:** `docs/handoff/PR79_S32_Review.txt` (S3.2 approved; blockers:
    the raw `runtime()` handle, promote vs checkpoint).
    - `runtime()` is removed. `Engine::DataPlane`, a counted lease that
      `stop()` waits for, is now the only outside path to shard work.
      `RuntimeView` gives read-only facts. Callers were migrated
      mechanically.
    - `control_mu_` covers the whole of `checkpoint()` and `promote()`, so
      the two linearize.
    - The runtime role is an atomic; `cfg_` is no longer mutated.
    - `term()` and `lease_block()` read a published view.
    - `CheckpointReport` gains `standby` and `term`.
-   **Review:** independent review, no blockers. Four should-fix items
    fixed or mitigated, six notes handled
    (`docs/ENGINE_LIFECYCLE.md` section 11).
-   **Tests:** R1-R3, C1-C4 (`tests/test_lifecycle.cpp`); five negative
    mutations.
-   **Evidence:** `bench/results/s33-validation-devvm-20261108/`.
-   **Next action:** review; S3 closes if clean. No S4, R640 load,
    CP-1A, competitors or follow-up intake slice.

### 2026-11-09 UTC --- Claude (Claude Code): S4 staggered final checkpoint sync, for review

-   **Classification:** REFINE (checkpoint final-sync scheduling).
    What is written, chunk size, window, `RWF_DSYNC`, phases, formats,
    recovery, manifest and superblock, commit rule, S1, S2, lifecycle,
    replication, promotion and `kEmitBacklog` unchanged.
-   **What:** `docs/handoff/PR80_S33_Review_S4_Authorization.txt` (S3
    complete; S4 authorized, only S4).
    - A ready part takes a ticket from the node's `SyncTokens` and syncs
      once its ticket is inside the window of K (`ticket < releases + K`);
      until then its step returns and the shard keeps serving.
    - The sync's completion returns the token first, before the fatal
      path.
    - `Config::ckpt_sync_tokens` / `--ckpt-sync-tokens`, default 0 =
      unlimited (the S3 path). K is a hypothesis; none is chosen.
    - Gauges (`ckpt_sync_state` 0/1/2, token waits, ticket), node counts
      (`Engine::sync_tokens()`), HEALTH `ckpt_sync_*`.
-   **Review:** independent review found no engine bug; a test race,
    overclaiming comments and env parsing fixed
    (`docs/S4_SYNC_TOKENS.md`).
-   **Tests:** S4-T1..T9, TC (`tests/test_s4_sync_tokens.cpp`); six
    negative mutations (T10).
-   **Evidence:** `bench/results/s4-validation-devvm-20261109/`.
-   **Next action:** review. No S5/S6, R640, CP-1A, comparators or
    follow-up intake slice.

### 2026-11-09 UTC --- Claude (Claude Code): S4.1 admin reply delivery and fairness wording, for review

-   **Classification:** REFINE (admin loop output; S4 documentation).
    No engine, token, checkpoint, format, recovery, lifecycle or
    replication change.
-   **What:** `docs/handoff/PR81_S4_Review.txt` (S4 core approved; S4.1
    required).
    - Admin replies now finish on POLLOUT. They are bounded by a write
      deadline and `kOutMax`, and a cut is visible as a missing newline.
      HEALTH no longer waits on a slow GAUGES reader.
    - The "granted in ticket order" claim is corrected to ordered
      eligibility plus eventual acquisition.
    - `waiting_peak` is clarified.
-   **Tests:** A1-A4 (`tests/test_admin_loop.cpp`); S4 T1-T9 unchanged
    and green.
-   **Evidence:** `bench/results/s41-validation-devvm-20261109/` (README):
    serial Release 43/43, ASan+UBSan 43/43 (run2; run1 cut by a task time
    limit, kept as invalid), TSan 43/43, zero sanitizer reports; negatives
    4 of 4 caught. The independent review's findings (A1 under TSan and
    four small ones) were fixed before these runs.
-   **Next action:** review. Then the follow-up intake slice if
    authorized. No S5/S6, R640, CP-1A or comparators.


### 2026-11-09 UTC --- Claude (Claude Code): follow-up intake backpressure design note, for review

-   **Classification:** design only (no code). Proposes a REFINE of the
    follow-up apply path; RECONSIDER options are listed, not chosen.
-   **What:** `docs/handoff/PR82_S41_Review.txt` approved PR #82, so S4
    is COMPLETE, and it authorized the design only.
    `docs/FOLLOWUP_INTAKE_DESIGN.md` recommends option D:
    - rings always drain;
    - the apply of follow-ups is gated on the shard's own WAL active
      bytes against a cap H;
    - per-pair credits (W) are counted when an item leaves staging;
    - node-link reads pause at L held items.
    It gives proofs B1-B7, tests F1-F9 and the negatives.
-   **Open for review:**
    - Q1, the derived-backlog policy (R1 recommended; a gate on the
      shard's own backlog deadlocks, section 7.1);
    - Q2, a limit on emits per op;
    - Q3, the defaults;
    - Q4, a `u32` WAL active-buffer doubling that wraps past 2 GiB
      (`storage.cpp:566-575`; also reachable through a standby's
      unbounded `append_raw`; proposed as its own small fix);
    - Q5, an owner-side follow-up gate for forwarded mutations (closes a
      B2 gap that exists today).
-   **Review:** an independent review found 3 HIGH, 6 MEDIUM and LOW
    items; all are corrected in the note (section 12).
-   **Next action:** review. No runtime, ring or drain change until then;
    no S5/S6, R640, CP-1A or comparators.

### 2026-11-09 UTC --- Claude (Claude Code): WalStream active-buffer overflow fix

-   **Classification:** REFINE (a storage fail-stop; formats unchanged).
-   **What:** this is the first step of `docs/handoff/PR83_Design_Review.txt`
    (option D approved as the base architecture; R1 rejected).
    `WalStream::ensure_capacity` doubled a u32 capacity, which wrapped
    past 2 GiB. Now:
    - growth is checked in u64 (`grown_capacity`);
    - `WalConfig::max_active_bytes` is explicit (default and hard maximum
      1 GiB);
    - `append` and `append_raw` fail stop before any state change.
-   **Tests:** `test_wal_capacity` C1-C5; negatives 5 of 5. Serial
    Release, ASan+UBSan and TSan all 44/44, with zero reports
    (`bench/results/walcap-validation-devvm-20261109/`).
-   **Known limit:** a standby has no receive-side bound; it now fails
    stop at 1 GiB.
-   **Next action:** FOLLOWUP_INTAKE_DESIGN rev2, then review.

### 2026-11-09 UTC --- Claude (Claude Code): follow-up intake design rev2, for review

-   **Classification:** design only (no code). REFINE of option D, as
    approved in `docs/handoff/PR83_Design_Review.txt`.
-   **What:** `docs/FOLLOWUP_INTAKE_DESIGN.md` revision 2:
    - R1 is dropped, as the review rejected it;
    - the reply-only contract is specified as enforced: a follow-up may
      emit only to its source, and at most once;
    - `OpDescriptor::max_emits` is enforced (default 0), with Account's
      actual maxima declared;
    - an origin **exchange budget X**, checked only at client admission
      (refused, never queued), makes the sender bound B2 structural
      intra-node by conservation (section 6.2);
    - D is kept: drain always, H = max(2B, B+R) with H >= B+R hard, W,
      the owner gate (now also X) and link pausing L;
    - cross-node end frames are specified as sub-slice D.2, a wire
      change.
-   **Open for review:** Q1 resume pacing by X; Q2 build D.1 then D.2;
    Q3 defaults (all hypotheses); Q4 a declared follow-up flag on ops;
    Q5 approve X, a new client-visible gate beyond the approved D.
-   **Review:** an independent review found 1 HIGH (missing drop paths
    in the exit table, which would leak the budget), 6 MEDIUM and 4 LOW;
    all are corrected in the note (section 13.1).
-   **Next action:** review. No implementation of D; no S5, S6, R640,
    CP-1A, comparators or B2 snapshot work.

### 2026-11-09 UTC --- Claude (Claude Code): follow-up intake design rev2.1 (review conditions)

-   **Classification:** design only. REFINE.
-   **What:** cody approved rev2 with conditions
    (`docs/handoff/PR85_Design_Review.txt`; Q1-Q5 yes, Q3 as hypotheses).
    `docs/FOLLOWUP_INTAKE_DESIGN.md` section 3.9 adds them:
    - a per-invocation emit reservation in `validate`
      (`OpCtx::reserve_emits`), which X checks after validation and
      before mutation. Static `max_emits` stays the hard ceiling, and
      `transfer` reserves 0 when `local(to)` succeeds;
    - a coalesced, paged resume: one scan per shard plus owed state,
      paged under X;
    - B2 updated (no resume term), and tests F12-F15.
-   **Next action:** implement D.1, then return it for review. D.2 is a
    separate slice, required before S6.

### 2026-11-09 UTC --- Claude (Claude Code): follow-up intake D.1 (intra-node), implementation

-   **Classification:** implementation of the approved design. KEEP
    (option D, reply-only contract, X, owner gate); REFINE (as-built
    details in `docs/FOLLOWUP_INTAKE_DESIGN.md` 3.9.6).
-   **What:** the H gate per item at apply, the per-pair window W
    returned when an item leaves staging, the exchange budget X checked on
    the invocation's reservation after validate (sequenced replays
    answered before it), the owner gate, link reads paused at L, a
    coalesced paged resume under X, and the contract checks (`max_emits`,
    the `followup` flag, reply-only, `max_resume_emits`).
    `tests/test_intake.cpp`: F1-F8, F10-F15 and G1 (owner gate).
    Older backlog-gate tests run with `exchange_gate` off; A6 with H and
    W off (3.9.6 says why).
-   **Defect found and fixed on site:** link reads removed a connection
    from epoll whenever the per-poll budget ran out, even when not paused,
    and never re-added it; `test_cluster` stalled. Now removed only while
    paused.
-   **Defect found by the independent review and fixed:** the first
    resume pass after start sent re-emits of objects changed before the
    pass as if durable (lsn 0), so a crash could keep a credit and lose
    its debit. Each re-emit now waits for the WAL position when its hook
    ran (F16, negative N15). Also: a link frame to a non-followup op is
    dropped instead of aborting the node (checked at the sender instead);
    the design's claim that `quiesced()` counts a resume scan corrected
    (it does not; counting it could hang a stop).
-   **Not met in D.1 (D.2 scope):** a sender is not bounded across nodes
    (its exchange ends at the link). P1 performance not run.
-   **Test defect found by TSan and fixed:** F11 compared two shards'
    stats read in the wrong order (x before d), so d could end exchanges
    between the reads; reading d first is sound. The failed CHECK then
    ran exit() with engine threads live, which crashed a shard and hung
    TSan; test_intake now uses _Exit on a failed check and a 2400 s ctest
    timeout.
-   **Evidence:** `bench/results/intake-d1-validation-devvm-20261109/`
    (README lists every run in order). Headline: Release run 4 45/45,
    ASan+UBSan run 1 45/45 with 0 reports, TSan run 3 45/45 with 0
    warnings, negatives 12/12. Release runs 1-3, TSan runs 1-2 kept with
    their causes (disk allowance; witness "primary up" logging race,
    proposed as a separate fix; F11; a container restart).
-   **Next action:** WAIT for the D.1 review. No D.2, S5, S6, R640,
    CP-1A, comparators or B2 snapshot work.

### 2026-11-10 UTC --- Claude (Claude Code): D.1 closure PR (PR #87 review)

-   **Review:** the D.1 core was APPROVED and D.1's completion was held
    on three items (`docs/handoff/PR87_D1_Review.txt`). Classification:
    KEEP (D.1 as approved); REFINE (operability, a witness logging fix).
-   **Witness fix (defect found during D.1 validation, fixed on site):**
    `snc_witness` printed "primary up" only from its own proposal. A
    witness that learned the chosen space from a peer's COMMIT first
    printed nothing. It now prints the line once, from whichever path
    sees the space served first. The regression test is `test_health`
    T12 (the witness's node paths cut, then healed); it is
    deterministic: the old witness fails it 3/3, the fixed one passes
    3/3.
-   **Operability:** 33 `intake_*` gauges per shard on the admin
    `GAUGES` line. They give the effective H, R, W, X and L and each
    gate's on/off, plus the exchange, staging, window, link-hold, gate
    and resume state and counters. They are published from existing
    counters and change no decision. Tests: `test_intake` F12, F8 and
    G2; `test_gauges_admin` T8d.
-   **P1:** preregistered before the run, on the dev VM, against
    rollback. 110/110 runs were valid. The default (W 64, X 1024) is
    within rollback's range. X = 256 is about 5% below on uniform
    transfers and refuses 4-5% of cross-shard transfers. No default
    changed (`bench/results/intake-d1-closure-devvm-20261110/p1/REPORT.md`).
-   **Also fixed:** `test_transfer` leaked three /tmp dirs per pass
    (PR #88). The new gauge test read the seqlock once and failed
    under TSan (test only; it now reads until consistent).
-   **Evidence:** `bench/results/intake-d1-closure-devvm-20261110/`
    (README lists every run).
-   **Next action:** WAIT for the closure review. No D.2, S5, S6, R640,
    CP-1A, comparators or B2 snapshot work.

### 2026-11-10 UTC --- Claude (Claude Code): PR #89 review filed; Agent-SNC doc filed

-   **Review:** PR #89 APPROVED; follow-up intake D.1 COMPLETE; D.2
    (cross-node exchange-end accounting, wire change) authorized as the
    next separate reviewed slice, with its acceptance list
    (`docs/handoff/PR89_D1_Closure_Review.md`, verbatim).
-   **Filed:** cody's Agent-SNC v0.1 architecture synthesis, verbatim
    (`docs/handoff/AGENT_SNC_ARCHITECTURE_V0_1.md`). Design input only:
    it authorizes no Agent-SNC, Event Fabric or Rust work.
-   **Next action:** D.2. Still forbidden until D.2 is approved: S6, the
    R640 campaign, a CP-1A rerun, comparators, B2 begin-snapshot work,
    and S5 unless separately justified by evidence.

### 2026-11-10 UTC --- Claude (Claude Code): D.2 design, for review

-   **What:** `docs/CROSS_NODE_EXCHANGE_DESIGN.md`. It is design only, as
    cody chose ("design first"). No D.2 code until it is approved.
-   **Mechanism:** an exchange stays counted at its origin until it ends
    on either node. Data frames keep 64 bytes and gain two origin bits.
    The peer counts what it holds per origin and sends coalesced ENDs.
    After any connection change, the peer's SYNC reports what it
    physically holds and what it received on the origin's current
    connection, and the origin overwrites its count with the exact value.
    Heartbeats and silence detection turn a partition into a drop, and
    release frees a dead peer's count. A pushing shard adopts uncounted
    items. Wire v2 is fail-closed.
-   **KEEP / REFINE / RECONSIDER:**
    -   KEEP the D.1 mechanisms.
    -   REFINE the section 3.6 D.2 sketch: SYNC replaces generations,
        because of flap amplification and restart collisions (2.3).
    -   RECONSIDER nothing.
-   **Acceptance mapping:** sections 4-6, tests X1-X12 (with X7b),
    negatives ND1-ND14.
-   **Pre-review:** an adversarial agent review of the first draft found
    7 issues. They are all fixed and listed in section 12:
    -   F1: a leak on a foreign-link purge;
    -   F2: a fenced primary's second incarnation, now counted per
        incarnation;
    -   F3: silence detection versus read pausing;
    -   F4: nonce resets;
    -   F5: double-counting wording;
    -   F6: a one-way failure blocking release;
    -   F7: bounds.
-   **Questions:** section 10. They cover the version policy, release,
    adoption above X, SYNC instead of generations, and the timer defaults.
-   **Next action:** WAIT for the cody/Codex design review.

### 2026-11-10 UTC --- Claude (Claude Code): PR #91 review filed; D.2 design rev2, for review

-   **Review:** PR #91 got DESIGN DIRECTION APPROVED, IMPLEMENTATION HOLD.
    It is filed verbatim as `docs/handoff/PR91_D2_Design_Review.md`.
    There were four blockers, plus explicit release and adoption terms in
    B2.
-   **Rev2:** `docs/CROSS_NODE_EXCHANGE_DESIGN.md` is rewritten.
    -   Out connections stay UNBOUND until an exact SYNC from the
        receiving instance names their nonce.
    -   Invariant M gives one live links instance per (group, shard,
        member), from listener-before-links and a data-dir lock. So
        entries per link are at most the member count, and an entry
        retires only on its own member's new incarnation.
    -   State is per entry, END debt is never combined, and every field
        has a defined transition.
    -   Release is a quarantine: it resets the Out connection, sends no
        counted DATA until re-binding, and keeps a non-increasing debt.
    -   Adoption is replaced by drop-to-resume, so `live_s < X +
        max(E, Rr)` holds exactly.
    -   B2: physical ≤ live + D, with D ≤ Q_o(X + max), independent of
        churn.
    -   Tests now run X1-X18, with negatives ND1-ND20. Section 13 maps
        every review item.
-   **KEEP / REFINE / RECONSIDER:**
    -   KEEP the approved direction: origin counting, END, SYNC, 64-byte
        DATA, fail-closed, no `TCP_USER_TIMEOUT`.
    -   REFINE binding, release, incarnations and the proof.
    -   RECONSIDER adoption, which is removed.
-   **Next action:** WAIT for the rev2 review. No D.2 code.

### 2026-11-10 UTC --- Claude (Claude Code): PR #92 review filed; D.2 design rev3, for review

-   **Review:** PR #92 got DESIGN REV2 SUBSTANTIALLY APPROVED WITH TWO
    CORRECTNESS BLOCKERS, IMPLEMENTATION HOLD. It is filed verbatim as
    `docs/handoff/PR92_D2_Design_Rev2_Review.md`.
-   **Rev3 (narrow):** `docs/CROSS_NODE_EXCHANGE_DESIGN.md`.
    -   HelloAck proves identity only (IDENTIFIED). A link is BOUND only
        after both the HelloAck and the exact SYNC naming the current
        connection (nonce and `conn_seq`, `pushed = 0`), in either order.
        No counted DATA before BOUND.
    -   FINAL is removed. Only a SYNC naming the current connection
        applies; all others are ignored and counted. No history of old
        connections is kept. Lost items drop out at the next binding, or
        by quarantine, which gains a not-bound trigger.
    -   On silent retirement, the old sockets are fenced (removed from
        epoll and reset) before the entry retires and the new
        incarnation is accepted.
    -   `blocked_since_` survives the links closing, so quarantine comes
        at most `T_hb + T_release` after the block, matching X19.
    -   An independent adversarial check of the draft found nine issues
        (SYNC/binding cycle, SYNC routing and stream position, field
        names, 3.3, fencing in every link state, blocked-bit delivery,
        incarnation order); all fixed, listed in section 12.
    -   Tests X19b, X24-X27 and negatives ND27-ND35 added; X3/X4 check the
        accounting equation at every exact SYNC. Section 14 maps every
        review item.
-   **KEEP / REFINE / RECONSIDER:**
    -   KEEP the rev2 architecture as reviewed.
    -   REFINE the reconciliation state machine, fencing and timing.
    -   RECONSIDER the FINAL SYNC, which is removed.
-   **Next action:** WAIT for the rev3 review. No D.2 code.

### 2026-11-10 UTC --- Claude (Claude Code): PR #93 review filed; D.2 design rev4, for review

-   **Review:** PR #93 got REV3 CORE PROTOCOL APPROVED, IMPLEMENTATION
    HOLD ON TWO NARROW CORRECTNESS ITEMS. It is filed verbatim as
    `docs/handoff/PR93_D2_Design_Rev3_Review.md`. Q9 (remove FINAL) and
    Q10 (not-bound quarantine) were approved.
-   **Rev4 (narrow):** `docs/CROSS_NODE_EXCHANGE_DESIGN.md`.
    -   SYNC accounting barrier: the SYNC is appended FIFO after every
        byte already in `Out::buf`, whose frames have already done their
        accounting at `push`. It preempts only work not yet pushed, and
        its fields are read at the append. HEARTBEAT follows the same
        rule.
    -   The incarnation is a persistent per-member generation
        (`links_generation`, with CRC). It is incremented and made
        durable under the data-dir lock before the listener or any Out
        connection opens. A bad file fails closed, and no clock or
        randomness is involved. A restored data directory needs
        `--links-generation-min`.
    -   X28/ND36 and X29/ND37 added. X3/X4 record `count_`, `held_for_`,
        `pushed` and `rx` at the barrier and at the apply. Section 15
        maps the review.
-   **KEEP / REFINE / RECONSIDER:**
    -   KEEP everything approved through rev3.
    -   REFINE the SYNC stream position.
    -   RECONSIDER the clock-based incarnation, which is replaced.
-   **Next action:** WAIT for the rev4 review. No D.2 code.

### 2026-11-10 UTC --- Claude (Claude Code): PR #94 review filed; D.2 implementation authorized

-   **Review:** PR #94 (design rev4) APPROVED; D.2 implementation
    AUTHORIZED. Filed verbatim as
    `docs/handoff/PR94_D2_Design_Rev4_Review.md`.
    `--links-generation-min` is approved with fail-closed semantics.
-   **Next action:** implement D.2 as one PR, in the design's section 9
    commit order, each commit green. Run X1-X29 (with X19b), ND1-ND37,
    and the Release, ASan+UBSan and TSan serial suites, keeping every
    attempt. Then return it for independent review. S5, S6, R640, CP-1A,
    comparators and B2 begin-snapshot stay forbidden.


### 2026-11-10 UTC --- Claude (Claude Code): D.2 implemented, for independent review

-   **What:** D.2 cross-node exchange accounting, implemented to design
    rev4 in the section 9 commit order (steps 1-10). Later commits fix
    what validation found. Evidence:
    `bench/results/xnode-d2-validation-devvm-20261110/README.md`.
-   **Results:**
    -   Release, ASan+UBSan and TSan complete serial suites pass 47 of 47
        at beda8a2. 66d5145 changes only X4, and test_xnode passes there
        in all three builds.
    -   X1-X32 with X19b, plus the process tests x6, x7, x7b and x9, pass.
    -   Negatives: 36 of 39 caught at beda8a2. ND10 and ND24 hit
        unreachable branches. ND7 was missed by chance; X4 now forces the
        case, and ND7 is caught 3 of 3.
    -   P2 shows no measurable cost.
-   **Product defects found and fixed on site:**
    -   A rejoining links instance never bound.
    -   The blocked bit could arrive late under traffic.
    -   A single stale heartbeat could reset a healthy Out connection
        (X15, then X32; ND38).
    -   The step 9 gauge publish was slower than its 50 us interval under
        TSan, which blocked slot moves (bisected to a69da05).
-   **Disclosures:**
    -   The step 10 commits from 8ef83d3 to 6489cec are not green in every
        build. The fixes are later commits; history was not rewritten,
        because 8ef83d3 was already pushed.
    -   A pre-D.2 data directory needs `--links-generation-min 1` once.
-   **KEEP / REFINE / RECONSIDER:**
    -   KEEP the rev4 protocol as approved.
    -   REFINE the meaning of "holds for T_dead" in design 2.10: it must
        be shown by fresh heartbeats.
-   **Next action:** WAIT for independent review of the D.2 PR. Do not
    merge it, and do not call D.2 complete until it is approved. S5, S6,
    R640, CP-1A, comparators and B2 stay forbidden.

### 2026-11-11 UTC --- Claude (Claude Code): PR #95 review 1 fixed, returned for review

-   **What:** the four items of review 1
    (`docs/handoff/PR95_D2_Implementation_Review.md`) are fixed on site,
    without rewriting history. Final head 2bccdbe. Engine code is the same
    from b77937e. Evidence:
    `bench/results/xnode-d2-review-fixes-devvm-20261110/README.md`, with
    every run in order.
-   **Fixes:**
    1.  The explicit generation file is flocked (X33, process x33).
    2.  The blocked bit is retried on both edges (X34).
    3.  END v2 layout: n in source.hi, target incarnation in target.lo
        (X35; design 2.2 byte table).
    4.  ND10/ND24 are closed by proofs I1/I2 (design 2.9.1). Their
        branches are invariant checks, and the negatives are premise
        mutations. X12c was added because ND24 went uncaught in attempt 1.
    -   New negatives: ND39, ND40, ND41.
-   **Results at 2bccdbe:**
    -   Release, ASan+UBSan and TSan serial suites: 47 of 47 each.
    -   Complete test_xnode: 33 of 33. Process x6, x7, x7b, x33 and x9 pass.
    -   Negatives: 42 of 42.
    -   F8 passes on and off in all three builds.
    -   P2: on −1.0% vs off, inside the noise between rounds.
-   **Test defects fixed along the way:**
    -   q4 summed gauges published up to 84 ms apart.
    -   X4 relied on chance.
    -   test_intake F8/G1 did not allow legitimate S1 WAL-budget refusals.
-   **Environment:** low disk (6.8 GB free) failed b3 on main too. cody
    approved deleting about 17 GB of leaked test dirs, and gave a standing
    OK to delete test scratch after every run.
-   **Disclosures:** two failures have no root cause established: paxos c2b
    in Release run 2, and one F8 links-up timeout in 1,000 runs. Both
    passed on rerun, and both are recorded.
-   **KEEP / REFINE / RECONSIDER:**
    -   KEEP the rev4 protocol.
    -   REFINE: the negatives must be checked against a test that leaves the
        mutated state in place (as X12c does), not only by
        whether they apply.
-   **Next action:** WAIT for independent review of PR #95. Do not merge
    it, and do not call D.2 complete. S5, S6, R640, CP-1A, comparators,
    B2, Agent-SNC, Rust and DPDK/VPP stay forbidden.

### 2026-11-11 UTC --- Claude (Claude Code): PR #95 APPROVED, D.2 COMPLETE, merged

-   **What:** the final independent review
    (`docs/handoff/PR95_D2_Implementation_Final_Review.md`) approved
    PR #95. D.2 is COMPLETE. Validated at 2bccdbe; product code b77937e.
    Evidence: `bench/results/xnode-d2-review-fixes-devvm-20261110/`.
-   **Observations carried forward:** one paxos c2b deadline failure and
    one F8 links-up timeout, neither with a root cause. If either
    recurs, investigate it on site.
-   **Hardware:** the R640 now has all six memory channels per socket
    populated. Manifest `bench/manifests/r640-main-20261106d.txt` is no
    longer valid for new evidence. The old CP-1A results stay valid for
    the old configuration.
-   **Next action:**
    1.  Recapture the R640 manifest on merged main (governor
        performance, numa_balancing 0, dmidecode showing 6 of 6 channels
        per socket).
    2.  Update `docs/R640_TOPOLOGY.md`.
    3.  Return both for review.
    -   Not authorized: S6, CP-1A, comparators, baseline freeze,
        Agent-SNC, Rust and DPDK/VPP.

### 2026-11-11 UTC --- Claude (Claude Code): R640 manifest e, manifest-baseline closure

-   **What:**
    -   PR #95 is merged and D.2 is COMPLETE.
    -   The R640's RAM is now 12 × 32 GB DDR4-2400, in A1-A6 and B1-B6:
        six of six channels per socket, 384 GB nominal, 376 GiB usable.
    -   Manifest e (`bench/manifests/r640-main-20261111.txt`, sha256
        `768056bb...c27b6`) was captured on the host at d0d3bb7. Its
        review APPROVED the capture.
-   **Changed (branch r640-manifest-20261111):**
    -   `docs/R640_TOPOLOGY.md` 2d: manifest e supersedes d for all future
        evidence.
    -   `bench/pilot_plan.json`: only the manifest pin
        (`approved_manifest_sha256`, `_approved_manifest`).
    -   `docs/PILOT_PLAN.md` 2: the host is manifest e, and the section
        says why changing the pin is permitted.
    -   No method, workload, allocation, rate, threshold, seed or metric
        changed.
    -   Manifest d and the old CP-1A results stay as historical evidence.
-   **Next action:** return the closure for review. Do NOT run CP-1A, S6,
    comparators, Agent-SNC, Rust or DPDK/VPP until they are explicitly
    authorized.

### 2026-11-11 UTC --- Claude (Claude Code): PR #97 approved, manifest-baseline gate closed

-   **What:** cody's final review of PR #97 (head f9c2151) APPROVED it:
    manifest e is the R640 hardware baseline and the closure is COMPLETE.
    Filed verbatim as `docs/handoff/PR97_Manifest_Closure_Final_Review.md`.
-   **Next authorized task (same file):** R640 S2 pacing re-derivation and
    S6 preregistration. Freeze the post-merge main SHA, verify the host and
    the /srv/snc-data filesystem identity, run `bench/ckpt_walk_cost` on the
    R640, derive pacing values numerically, write the S6 preregistration
    (reference = same-SHA no-checkpoint median), then stop for review/GO.
-   **Still not authorized:** S6 data, CP-1A rerun, comparators, CRITERIA
    freeze, S5/ioprio, B2, Agent-SNC, Rust, DPDK/VPP.

### 2026-11-11 15:10 UTC --- Claude (Claude Code): R640 pacing re-derivation and S6 preregistration (for review)

-   **Commit/PR:** branch `r640-s2-pacing-s6-prereg`. Evidence and docs only;
    no product code changed.
-   **Code identity:** merged post-PR97 main `0dbd4c7`, RelWithDebInfo
    build-s6; `ckpt_walk_cost` SHA-256 `4707dac1…5d2d2`.
-   **Host and filesystem:**
    - Governor and NUMA balancing reapplied; RAM as manifest e.
    - `/srv/snc-data` is the same ext4 filesystem manifest d measured:
      UUID `3bf857c8…`, created 2026-11-06 06:00:03, before manifest d.
    - No lazy init (all 28,616 groups `ITABLE_ZEROED`), no idle I/O.
    - What removed the 2.2 GB is not determined.
-   **Found:**
    - `ckpt_walk_cost` alone cannot measure the walk: the S3 dsync window
      stops steps, so `walk_us` is I/O wait. On one CPU, the step maxima
      are preemption (about 1 ms in every mode).
    - bpftrace uprobes on the unchanged binary give a legacy 256-ID step of
      171.6 us p50 (about 670 ns per ID, mostly `encode_record`) and a
      batch of 16 of 13.3 us p50 (16.4 p99).
    - The R640 values are min 20, max 65 and ceiling 155 us, batch 16,
      step 5 us. The dev-VM max and ceiling would let a step reach 0.68x
      and 1.55x of the legacy step.
    - **Blocker:** `snc_server` has no walk-budget flags. The proposed
      fix is a flags-only change, separately reviewed (S6_PREREG section 2).
-   **Next action:** review `docs/S6_PREREG.md` (section 9 lists the open
    decisions: the flags change, the max age, the pre-S1 build, the runner),
    then an explicit GO. Not done: S6 data, CP-1A, comparators, CRITERIA
    freeze.

### 2026-11-11 16:20 UTC --- Claude (Claude Code): S6 pacing CLI plumbing (PR #98 review section 7)

-   **Commit/PR:** branch `s6-pacing-cli`, on merged main `7700123`.
    Classified **REFINE** (tool flags only).
-   **What changed:**
    - `snc_server` gains `--ckpt-walk-batch`, `--ckpt-walk-min-us`,
      `--ckpt-walk-max-us`, `--ckpt-walk-ceiling-us` and
      `--ckpt-walk-step-us` over the existing `Engine::Config` fields.
    - Strict parsing; times 1 us to 60 s; `min <= max <= ceiling` on the
      effective values; every refusal exits 2.
    - It prints `ckpt_pacing: ...` (the effective values) at startup.
    - Defaults are unchanged, and nothing changed under `src/` or
      `include/`. `ckpt_walk_cost` is byte-identical to the characterized
      binary.
-   **Found:** before this, an inconsistent pacing config could only reach
    the Engine from code. With flags it would have reached
    `Engine::Engine`'s `invalid_argument` uncaught (abort); the negative
    checks show that path.
-   **Evidence/tests:**
    - `tests/test_ckpt_cli.py` C1-C5;
    - 5/5 negative mutations caught;
    - RelWithDebInfo 48/48;
    - ASan+UBSan 48/48 with 0 reports;
    - all in `bench/results/s6-pacing-cli-20261111/`.
-   **Next action:** independent review and merge. Then PR #98 section 8:
    `bench/s6.py` with rule and VOID tests, the dev-machine check that the
    current `net_bench` drives the `389b623` server, and the final
    `S6_PREREG.md` freeze. **S6 NOT GO.**

### 2026-11-11 UTC --- Claude (Claude Code): PR #99 approved, S6 pacing CLI complete

-   **What:** the final review of PR #99 (head 8d40447) APPROVED it and
    authorized the merge (fbf9ca9). S6 pacing CLI plumbing is COMPLETE.
    The TSan waiver is accepted for this parser-only slice only. Filed
    verbatim as `docs/handoff/PR99_S6_Pacing_CLI_Final_Review.md` and
    posted on PR #99.
-   **Next action (authorized):** the S6 runner and final preregistration
    as one separate PR (`bench/s6.py`, its rule and VOID tests, the
    dev-machine check that the current `net_bench` drives the `389b623`
    server, the `docs/S6_PREREG.md` freeze), returned for review.
    **S6 still NOT GO.**

### 2026-11-11 17:30 UTC --- Claude (Claude Code): S6 runner and final preregistration (for review, NOT GO)

-   **Commit/PR:** branch `s6-runner`, on main `91278d7`. Python, JSON and
    docs only; no C++ change.
-   **What:**
    - `bench/s6.py` runs the preregistered cells (N, P, H, C, C0 × 3,
      rep-major), with diag3's discipline and pilot.py's isolation.
    - It samples GAUGES and HEALTH every 100 ms (sampler on CPU 0, disk
      observer on CPU 36).
    - It judges by the exact rules: PASS/FAIL/VOID, one rerun only for
      window or harness VOIDs.
    - C0 runs the 389b623 server driven by the current net_bench.
    - `bench/s6_frozen.json` holds the binary hashes. A real run refuses
      until `runner_commit` (this PR's merge) and `go_record` are set in a
      docs-only freeze commit, and refuses any code change after that
      commit.
    - `docs/S6_PREREG.md` is final.
-   **Evidence/tests** (`bench/results/s6-runner-20261111/`):
    - `tests/test_s6.py` pins every boundary, VOID and rerun rule;
    - 19/19 mutations caught;
    - dry run: preflight ok;
    - real mode refused before any process;
    - compatibility: the current net_bench drove the 389b623 server on the
      Profile-A shape (errors 0, checkpoints done, exit 0, absent gauges
      reported absent). It ran on the R640, shortened, on the boot disk:
      not evidence.
-   **Found:**
    - Stale `__pycache__` bytecode can make mutation tests run the wrong
      code. Run them with `PYTHONDONTWRITEBYTECODE=1`.
    - The pre-S1 server refuses some INDEX ops under load (no S1
      admission). That is a valid status, and it does not count against
      C0's rule 7.
-   **Next action:** independent review. Then the docs-only freeze (merge
    SHA, GO record), then the explicit S6 GO. **S6 NOT GO.**

### 2026-11-11 18:40 UTC --- Claude (Claude Code): PR #101 review 1 closure items 1-4

-   **Commit/PR:** PR #101 (`s6-runner`), code at `3fa31ef`. Python and
    docs only.
-   **What:**
    1. Rule 7 requires the measured net_bench to exit 0 (a result, never a
       rerun).
    2. The sampler skips missed deadlines (`next_deadline`); no catch-up
       bursts.
    3. C and C0 must prove a checkpoint began inside the measured run;
       otherwise a window VOID, under the existing rerun policy.
    4. Storage identity on the resolved disk: mq-deadline, write back,
       fua=1, ext4, the UUID and all of rw, relatime, stripe=2.

    S6_PREREG.md is updated to match.
-   **Evidence:**
    - `bench/results/s6-runner-20261111/review1/` and `negative-review1/`;
    - K1, S1, W1, D1 added;
    - 28/28 mutations caught;
    - dry run: preflight ok;
    - real mode refused before any process.
-   **Next action:** independent re-review. Not merged. No freeze or GO
    record. **S6 NOT GO.**

### 2026-11-11 UTC --- Claude (Claude Code): PR #101 approved and merged; S6 freeze closure

-   **What:** the final review of PR #101 (head 68c3fe4) APPROVED the S6
    runner and preregistration. Merged as
    `63440b12288f9aae36c5309fa21b759d0c9a36fd`. Filed verbatim as
    `docs/handoff/PR101_S6_Runner_Final_Review.md`.
-   **Freeze closure (docs/identity only):** `bench/s6_frozen.json`
    `runner_commit` = that merge SHA; `docs/S6_PREREG.md` 1.2/1.3 record
    it. `go_record` stays null. No runner, test, C++, binary, pacing,
    threshold, cell, sampling, allocation or workload change.
-   **Next action:** final independent freeze verification, then an
    explicit S6 GO. **S6 NOT GO.**

### 2026-11-11 UTC --- Claude (Claude Code): S6 GO filed

-   **What:** PR #102 (freeze closure) APPROVED and merged (1567507). The
    S6 freeze is VERIFIED and an explicit S6 GO is issued, filed verbatim
    as `docs/handoff/S6_R640_GO_20261111.md`. `bench/s6_frozen.json`
    `go_record` points to it. S6_PREREG 1.3 now describes the three-step
    freeze. No runner, test, C++, binary, parameter or rule change.
-   **Next action:** the S6 run itself on the R640, once, with the frozen
    runner; then commit the results and open the S6 result-review PR, and
    stop. No parameter changes before the results. CP-1A, comparators,
    CRITERIA, S5, B2, Agent-SNC, Rust and DPDK/VPP stay unauthorized.

### 2026-11-11 18:50 UTC --- Claude (Claude Code): S6 R640 regression run (once, as frozen): FAIL

-   **Commit/PR:** branch `s6-result-r640-20261111`. Run at HEAD `e2aab62`
    under `docs/handoff/S6_R640_GO_20261111.md`. Results only; nothing
    tuned or edited.
-   **Result** (`verdict.json`): **FAIL**. Preflight clean, postflight
    identical, 15 reps, no VOID, no rerun. Every P rep fails rule 4 only:
    total p99.9 14.2-14.7 ms (limit 10 ms; N below 1 ms); max about 49 ms
    in each. Rules 1-3 and 5-7 pass: 0 refusals, lateness 0.025%, p99 at
    most 1.36x the N median, emits_peak at most 329, checkpoint
    1.49-1.56 s, correctness. Capacity guard holds (0.991).
-   **Reported, not judged:**
    - The about-49 ms P max is near the unbounded one-step begin snapshot.
      This is a hypothesis, not tested.
    - C refuses 38-40 M ops per closed-loop rep (`refused_followup`), while
      C0 refuses at most about 1 k, at equal completed throughput.
    - C0's final sync takes about 1.2 s; the current build's about 0.3 ms.
-   **Next action:** independent S6 result review. No tuning, rerun or
    CP-1A before it.

### 2026-11-11 19:15 UTC --- Claude (Claude Code): S6 write-window characterization (W1/W2), for review

-   **Commit/PR:** branch `s6-wchar-r640-20261111`. Preregistration and
    driver at `c13153f`, before data. Results only; no product code.
-   **Run:** `wchar.py` (imports the frozen `bench/s6.py`), 6 reps.
    Preflight and postflight identity clean; no VOID or rerun; 0
    refusals or errors.
-   **Result vs W4 (the S6 P reps):**
    - W1: chunk write EWMA 3.2-7.8 ms (vs 9.7-35), WAL EWMA peak 4.4-4.6 ms
      (vs 6.9-7.4), 0 s above WAL-high (vs 0.8-1.1), deposit/transfer
      p99.9 12.1-12.6 ms (vs 17.3-17.8), total p99.9 9.70 ms in all reps.
    - W2: write latency about halved, but WAL pressure and tail near W4.
    - Checkpoint about 1.5 s everywhere.
    - Neither reaches N (mutation p99.9 about 1.2 ms). Max about 49 ms is
      unchanged and unexplained.
    - `wal_flush_max_us` (about 47 ms) is a since-start mark present in N
      too, so it is not a cause.
-   **Next action:** independent review chooses REFINE #1 or another
    path. No W chosen; S6 not rerun.

### 2026-11-11 20:00 UTC --- Claude (Claude Code): S6 REFINE round 1 (W=1): PASS, for review

-   **Commit/PR:** branch `s6-refine1-r640-20261111`. Preregistration,
    overlay and tests at `3acad8c`, before data. No product code.
-   **Run:** P1/H1/C1 = S6 P/H/C plus `--ckpt-window 1`, 3 reps each, once
    (19:40-19:51 UTC). S6 N and C0 reused read-only. Preflight and
    postflight clean; no VOID or rerun.
-   **Result:** **PASS**.
    - All three P1 reps pass all seven original rules: p99.9 9,961,472 ns
      (limit 10,000,000; a thin, bucket-edge margin), p99 at most 950,272
      (limit 958,464), 0 refusals, lateness 0.025%, checkpoint about
      1.55 s.
    - Capacity: median C1 4,353,886, against at least 3,815,353.
    - H1 is about equal to H (no pathology).
-   **Still open:** the about-49 ms max; mutation p99.9 about 12 ms vs N's
    1.2; the begin snapshot.
-   **Next action:** independent review. No CP-1A, default change or
    adaptive window.

### 2026-11-11 20:40 UTC --- Claude (Claude Code): CP-1A configuration closure (for review)

-   **Commit/PR:** branch `cp1a-config-closure`. Python, JSON and docs
    only; no benchmark run, no product change.
-   **Why:** PR #106's review found that `bench/pilot.py` passed only
    `--checkpoint-s 60`, so CP-1A would have run the compiled defaults
    (W=4: the S6 failure).
-   **What:**
    - `pilot_plan.json` gains `profiles.A.checkpoint` (checkpoint 60 s,
      pacing on, 16/20/65/155/5, target 30 s, max age 60 s, dsync,
      window 1, tokens 0). The top-level `checkpoint_s` is folded in. New
      plan SHA-256 `568e9874…`; nothing pinned the old one.
    - `pilot.py` `server_args`/`checkpoint_args` emit all twelve flags
      from the plan, and refuse missing or unknown keys.
    - `profile_check.py` `PROFILE_REQUIRED["A"]`: each flag exact, or
      refused, with no deviation route. C unchanged; B and D untouched.
-   **Evidence** (`bench/results/cp1a-config-closure-20261111/`):
    - tests for the command, Profile C, plan provenance and 13
      wrong-value cases plus 12 missing-flag cases;
    - 9/9 mutations caught;
    - the real `snc_server` started with the generated flags and printed
      exactly the approved values;
    - the Python gate: 7 tests pass.
-   **Next action:** independent review. Then freeze HEAD and the plan
    hash, then an explicit CP-1A GO. No CP-1A before that.

### 2026-11-11 21:00 UTC --- Claude (Claude Code): CP-1A freeze interlock (for review)

-   **Commit/PR:** branch `cp1a-freeze-interlock` (`850ad0a` plus docs).
    Changes `bench/pilot.py` and tests, and adds `bench/cp1a_frozen.json`;
    no plan, guard, workload or C++ change; no pilot run.
-   **What:** a real pilot refuses, before building or starting anything,
    unless:
    - `runner_commit` is set and an ancestor of HEAD, with only docs,
      AGENTS.md, the freeze file and results changed since;
    - the plan SHA is `568e9874…` and the manifest SHA `768056bb…`;
    - a filed GO record exists.

    `--quick` is unchecked and never evidence. Actual identities are
    recorded.
-   **Design note:** `runner_commit` is null, not PR #107's merge.
    This PR changes `pilot.py`, so the runner must be this PR's merge,
    recorded in a coordination-only commit (the S6 pattern).
-   **Evidence:**
    - interlock tests against a real temporary git repo;
    - 10/10 mutations caught;
    - gate 6/6;
    - real-mode preflight refused before any process, for exactly the
      unset runner and GO.
-   **Next action:** independent review. Then runner_commit, the GO
    record and go_record, verification, and the full CP-1A. No CP-1A
    before that.

### 2026-11-11 UTC --- Claude (Claude Code): PR #108 merged; CP-1A freeze closure

-   **What:** the final review of PR #108 (head d79f5a3) APPROVED the
    CP-1A freeze interlock, merged as `4250b32aa5e1fdfa34f15b56f8e124b4d3cc73e8`. Filed verbatim as
    `docs/handoff/PR108_CP1A_Freeze_Interlock_Final_Review.md`.
-   **Freeze closure (identity/coordination only):** `bench/cp1a_frozen.json`
    `runner_commit` = that merge SHA. The plan and manifest hashes are
    unchanged; `go_record` stays null. No runner, plan, guard, test, C++,
    workload, allocation or methodology change.
-   **Next action:** independent freeze verification, then the explicit
    CP-1A GO. **CP-1A NOT GO.**

### 2026-11-11 UTC --- Claude (Claude Code): CP-1A GO record (for review)

-   **What:** PR #109 (freeze closure) APPROVED and merged (f3c581f); the
    CP-1A freeze is VERIFIED. The CP-1A GO is filed verbatim as
    `docs/handoff/CP1A_R640_GO_20261111.md`, and `bench/cp1a_frozen.json`
    `go_record` points to it. `runner_commit`, the plan hash and the
    manifest hash are byte-for-byte unchanged.
-   **Next action:** independent review of this GO-record PR. After it
    merges, run the full SNC-only CP-1A from the beginning at exactly that
    merge commit (no commit in between), then the result-review PR, and
    stop.

### 2026-11-12 UTC --- Claude (Claude Code): CP-1A R640 result (for review)

-   **What:** PR #110 merged (b2948a3): CP-1A GO. The full SNC-only CP-1A
    ran once at exactly b2948a3, 2026-11-11 21:18:13 to 2026-11-12
    00:27:53 UTC, exit 0, no abort; preflight and freeze gate clean,
    frozen binaries. Evidence unchanged in
    `bench/results/cp1a-r640-20261111/`. A: S 1,090,948, objective
    654,569 (p99 933,888 ns), no knee, capacity 4,031,898. C: S 5,775,584,
    objective 3,951,715 (p99 524,288 ns), knee 911,934, capacity
    6,030,447. Flagged: A's S is set by 33 refusals in one rep at
    1,309,138; A's duration check drifts (PILOT_PLAN §6: back to review);
    `test_pilot` red on main since #110.
-   **Next action:** independent review of the CP-1A result. Nothing else
    is authorized (no comparators, CRITERIA freeze, REFINE round 2).

### 2026-11-12 UTC --- Claude (Claude Code): CP-1A Profile-A duration validation (for review)

-   **What:** PR #111 APPROVED and merged (8a6684e): CP-1A evidence valid
    and complete; CRITERIA HOLD for one Profile-A duration validation.
    Preregistered and pushed before data (a5d082b;
    `bench/results/cp1a-a-duration-r640-20261112/PREREG.md`): 9 runs at
    654,569 ops/s, 60/120/240 s x 3, via `bench/pilot.py` unchanged.
    The driver test caught 12/12 mutants. Ran 01:59 to 02:23 UTC, no abort:
    **PASS**. That is 9/9 sustained, 0 refusals; median p99 60 s 1,474,560,
    120 s 1,146,880, 240 s 1,507,328 ns, all within bound 1,559,875 ns
    (D = 0.0578580166). Flagged: this session's p99 is about 1.58 ×
    CP-1A's 933,888 ns at the same rate and on the same run path (a
    between-session shift the test does not measure); 240 s is at 96.6%
    of the bound, about one histogram bucket.
-   **Next action:** independent review. Nothing else is authorized (no
    CRITERIA freeze, comparators, REFINE round 2).

### 2026-11-12 UTC --- Claude (Claude Code): R640 storage/session-state investigation (for review)

-   **What:** PR #112 APPROVED as evidence (e221225): the mechanical PASS
    stands; CRITERIA HOLD. Read-only capture of the data SSD, filesystem,
    trim history and host state in
    `bench/results/r640-storage-state-20261112/` (REPORT.md). Key facts:
    - `fstrim.timer` trimmed 3.78 TB of `/srv/snc-data` at 2026-11-11 15:09
      UTC, about 6 h before CP-1A; no trim since (no `discard` mount option);
      about 3.8 TB has been written since the boot that preceded it.
    - CP-1A's objective reps ran 22:31-23:00 at 0.90-0.95 ms; the
      validation, 01:59-02:23, shows a step to 1.47 ms after about 70-107 GB.
    - SMART: OK, 0% wear, 0 errors, max 41 °C since power-on; a background
      medium scan is active (79.61%, not snapshotted before).
    - DMAR faults at 15:09 are the boot disk's Marvell controller, not the
      data SSD.
    - No causal claim. METHOD_PROPOSAL.md proposes: A0, holding
      `fstrim.timer` (next run 2026-11-16 00:56 UTC); A1, per-session state
      snapshots; A2, a defined start state (recommended: trim + 30 min
      settle); B, a K=5-session between-session noise procedure with
      sentinels; C, a Latin-square blocked duration design judged by paired
      ratios.
-   **Next action:** independent review. No performance runs, CRITERIA
    freeze, comparators or REFINE round 2.

### 2026-11-12 UTC --- Claude (Claude Code): A0 done; A2-a reproducibility preregistration (for review, not run)

-   **What:** PR #113 APPROVED and merged (449e355): storage evidence
    accepted, A2-a selected, B approved with corrections B1-B4.
    -   A0, authorized: `fstrim.timer` disabled and inactive at 03:54 UTC.
        No trim run; no other trim path
        (`bench/results/a2a-storage-repro-r640/a0-fstrim-timer/`).
    -   METHOD_PROPOSAL.md revision 2 records the rulings and B1-B4.
    -   Preregistration, driver `a2a.py` (`bench/pilot.py` unchanged), test
        and proposed `sudoers-snc-a2a`. The plan: K=5 sessions, each an
        explicit `fstrim -v`, a 30 min settle, A1 snapshots, and S0 F1 C1 ...
        F5 C5 S1 at the 654,569 historical anchor. N_raw = 3 x max(between,
        max within) CV; STOP on a CV over 10%, a multimodal gap or an
        asymmetric sentinel. 19/19 mutants caught (17 on the first pass).
-   **Next action:** independent review of the preregistration before the
    first trim. Then install the sudoers file and run it once. Nothing else
    is authorized.

### 2026-11-12 UTC --- Claude (Claude Code): A2-a preregistration revision 2 (PR #114 review 1 corrections; not run)

-   **What:** review 1 returned CHANGES REQUIRED. Every item is applied in
    `bench/results/a2a-storage-repro-r640/` (PREREG.md revision 2,
    `a2a.py`, `test_a2a.py`, `negative/`):
    -   Sentinel limit fixed at 11/10, symmetric and inclusive, independent
        of N_raw (now a result only).
    -   A per-session guard before every trim: boot id, HEAD, clean tree,
        timer disabled/inactive, NUMA 0, governors, mount
        `/dev/sdb1 ext4 rw,relatime,stripe=2`, disk `sdb`, and the 4
        hashes. No rebuild.
    -   Trim proof: rc 0, mount named, bytes > 0, discard delta > 0.
    -   Settle judged: sdb +0 sectors written and +0 discarded, with `sync`
        before and after the trim. The idle baseline over 63 min showed
        +0/+0 (`pre-data/idle-baseline.txt`).
    -   Capacity validity: rc 0, not failed, errors, stale and index_errors
        all 0.
    -   A1 validated field by field (smartctl by parsed fields, not its rc
        bitmask).
    -   Multimodality is a supplementary signal only.
    -   INCOMPLETE (integrity) vs STOP (statistics) defined.
    -   Live read-only guard check: only "git tree not clean" (uncommitted
        edits). Mutants: 47/47 caught on the first pass.
-   **Next action:** independent review of revision 2. After final
    approval: install the sudoers file (record `visudo -c`) and run once.

### 2026-11-12 UTC --- Claude (Claude Code): A2-a preregistration revision 3 (PR #114 review 2; not run)

-   **What:** review 2 accepted revision 2 except one blocking point. Both
    `sync -f /srv/snc-data` calls now fail closed through `sync_fs(rec,
    stage)`, which records rc and output:
    -   a failed pre-trim sync stops with INCOMPLETE before the A1 pre-trim
        snapshot and the trim;
    -   a failed post-trim sync stops before the settle.
-   Adopted the optional item: the per-session guard requires
    `fstrim.service` inactive.
-   Tests cover both sync failures (nothing runs after them) and the new
    guard drift. Mutants: 54/54 caught on the first pass (47 + 7).
-   **Next action:** independent review of revision 3. After GO: install
    the sudoers file (record `visudo -c`) and run once.

### 2026-11-12 UTC --- Claude (Claude Code): A2-a preregistration revision 4, persistent device identity (not run)

-   **What:** the first morning preflight for the A2-a run refused after a
    reboot moved the data SSD from `sdb` to `sda`. No trim, no data, A0
    intact. Per `docs/handoff/A2a_Device_Identity_Correction_20261112.md`,
    revision 4 removes every kernel-name dependency:
    -   the data filesystem is resolved from `/srv/snc-data` and must have
        UUID `3bf857c8-0cb4-4c57-b9a5-14328e70b061`;
    -   its parent disk must be model `ARFX3840S5xnFTRI`, serial
        `S48LNA0M700325`, WWN `0x5002538b097f68a0`, and the by-id (WWN disk
        and partition) and by-uuid links must resolve to it;
    -   root commands and `sudoers-snc-a2a` use
        `/dev/disk/by-id/wwn-0x5002538b097f68a0[-part1]` (captured, not
        guessed; the three read-only commands were run through them);
    -   diskstats uses the SSD's kernel name resolved at run time;
    -   the identity is re-verified at the guard and three times inside each
        session; a changed mapping is INCOMPLETE.
-   Tests: new A5 (faked host: SSD as `sda` and `sdb`, HDD on the other name,
    wrong UUID / serial / model / WWN, wrong mounted filesystem, wrong by-id
    targets, name change) plus session runs with a decoy diskstats line;
    `a2a.py` and the sudoers file contain no `sdX` name. Mutants: 29/29
    caught. The revision-3 mutation runner is not in the repo, so its 54
    mutants were not re-run. `run()` / `extra_preflight` are not exercised
    offline.
-   **Next action:** independent review. Then sudoers install and the run.

### 2026-11-12 UTC --- Claude (Claude Code): A2-a storage-state reproducibility result: STOP (for review)

-   **What:** ran the PR #116 GO once (K=5, 60 runs, 16:05 to 19:57 UTC)
    from `main` `d5c07ca` after restoring governors and `numa_balancing`
    and installing the sudoers file. Complete and valid: all guards,
    explicit trims, syncs and 30 min settles (0/0 sectors) passed, on the
    SSD resolved by persistent identity (`sda` this boot).
-   **Verdict STOP**, one reason: the supplementary multimodal throughput
    signal (session-median gap 322,958 > 2 x 108,520; session 2 about 8%
    above the other four). Between-session CV p99 1.4%, thr 3.75%; max
    within p99 4.2%, thr 1.2%; sentinel ratios <= 1.053; N_raw 0.125;
    historical-anchor median p99 983,040 ns.
-   Out dir copied unchanged to `bench/results/a2a-storage-repro-r640/out/`
    (`diff -r` identical); `judge` reproduces the verdict.
-   **Next action:** independent review. Nothing else is authorized (no
    bracket, Latin square, CRITERIA, competitors, REFINE #2).

### 2026-11-12 UTC --- Claude (Claude Code): A2-a session-2 read-only postmortem (for review)

-   **What:** PR #117 merged (STOP accepted); did the authorized read-only
    postmortem from existing telemetry only (no run, no rerun).
    `bench/results/a2a-session2-postmortem-20261112/` (REPORT.md,
    tables.txt, postmortem.json, events.txt, current-counters.txt, raw/sa12
    unchanged + sha256, raw/journal-window.txt).
-   **Outcome B:** no unique host-state difference observable. Zero thermal /
    throttle / MCE / EDAC / storage-error events (cumulative since boot);
    no service, cron or process unique to session 2; SSD temperature,
    trim, settle, disk util / queue / await, pinned-CPU load all alike.
-   **Fingerprint:** server frames/recv 15.6 to 15.8 and frames/send 17.5
    to 17.9 in all 5 session-2 capacity runs vs 13.2 to 13.9 / 14.6 to 15.6
    in the other 20 (no overlap); batching identical at the anchor. Host
    side shows the same direction (fewer, larger loopback packets, a little
    less %sys / %soft); a consequence, not a cause.
-   **Limits:** sysstat interval 10 min, `-S DISK` only, so no CPU
    frequency, interrupts or per-run resolution; no `ipmitool` (BMC log not
    read). Throttle / EDAC counters are current, cumulative since boot, and
    labelled so.
-   **Next action:** review; REPORT.md ends with an unimplemented
    prospective-instrumentation proposal. Nothing else is authorized.

### 2026-11-12 UTC --- Claude (Claude Code): A2-a capacity-state characterization preregistration (for review, NOT RUN)

-   **What:** PR #118 merged. Per its NEXT AUTHORIZED TASK, wrote
    `bench/results/a2a-capacity-state-prereg-20261112/PREREG.md` and a
    read-only tool precheck (`precheck/availability.txt`). No benchmark, no
    SNC process, no install, no config change; only 1 to 3 s idle-host probes.
-   **Design:** K=5 sessions, A2-a start procedure, then S0 C1 C2 C3 S1 (25
    runs); frozen classifier frames/recv >= 15.0; six hypotheses with at most
    two primary metrics each plus two negative controls; descriptive
    separation rule; samplers on CPUs 34/70 only.
-   **Reviewer decisions needed:** (1) `perf` needs root (paranoid 4): proposed
    exact-command sudoers `sudoers-snc-capstate.proposed`, syntax-checked, not
    installed; (2) `turbostat` is unusable here ("Insanely slow TSC rate"),
    replaced by perf `msr/aperf,mperf,tsc` and `power/energy-*`; (3) observer
    effect cannot be tested without running; (4) about 33% chance of no
    large-batch session in K=5 if the A2-a rate (1 of 5) holds; (5) epoll_wait
    deliberately not traced (hot loop).
-   **Not written yet:** the driver `capstate.py`, its offline tests and
    mutation check (after the design is reviewed).
-   **Next action:** independent review of the preregistration. Nothing is run.

### 2026-11-12 UTC --- Claude (Claude Code): capacity-state prereg revision 2 + driver (for review, NOT RUN)

-   **What:** reviewer decisions recorded (sudoers for perf, MSR/perf instead of
    turbostat, observer effect accepted, K=5 kept, no epoll_wait trace). Correction
    applied: anchors have `--warmup 10 --drain-s 10`, so the anchor window is
    t0+10..t0+70 and capacity is t0..t0+60; samplers run a uniform 80 s; t_m-aligned
    snapshots (PREREG sections 0, 3).
-   **Driver written, offline-tested, NOT run:** `capstate.py`, `test_capstate.py`
    (ALL OK, starts no process), `mutate_capstate.py` (21/21 caught), real-format
    `fixtures/`. Instrumentation is injected by wrapping `pilot.subprocess.run`
    (pilot.py unchanged). `analyze` implements the frozen metrics, classifier and
    separation rule with no verdict.
-   **Not exercised offline:** real perf / sar / sudo / taskset, `pilot.Pilot`
    preflight, the real server and client. The sudoers file is still not installed.
-   **Next action:** review of revision 2 and the driver. Nothing is run; nothing else
    is authorized.

### 2026-11-13 UTC --- Claude (Claude Code): A2-a capacity-state characterization RESULT (for review)

-   **What:** ran the preregistered characterization (PR #119 merged, `main` `c86e43c`), 2026-11-12 22:59 to
    2026-11-13 about 02:10 UTC. 25 of 25 runs, `complete: true`, every returncode 0. Evidence in
    `bench/results/a2a-capacity-state-r640/` (RESULT.md, pilot.json, raw/, state/, instr/, characterization.json,
    SHA256SUMS). Out dir kept outside the tree and copied unchanged, except that the 25 `sar.sa` binaries (350 MB)
    are not committed (hashes in SHA256SUMS; originals in `/home/solo/capstate-r640` on the R640).
-   **Outcome: one state only.** All 15 capacity runs are large-batch (frames/recv 15.4 to 15.9; frames/send 17.3 to
    18.0), none normal-batch, in all 5 sessions. Capacity 4.26 to 4.34 M ops/s. Separation analysis not evaluable;
    per PREREG section 6 nothing is rerun. Effective MHz 3391.8, package power 180 to 184 W, instructions/op 4,448
    to 4,523, no THP, 0.14% pages on node 1: all constant across runs, so none discriminates.
-   **Instrument flag:** the server `sys_enter_recvfrom` count is 0.81 to 0.82 of the count implied by the server log
    in all 15 runs (limit 3%): flagged as an instrument defect per PREREG, runs kept. Cause not investigated.
-   **Limits:** the instrumentation (accepted observer effect) is the one known difference from A2-a, so this run
    cannot say whether it selects the state. No causal claim.
-   **Correction to an interim statement:** while the run was in progress I described the state as "slow" from
    throughput alone; the batching analysis shows the opposite (all large-batch).
-   **Next action:** independent review. Nothing else is authorized (no rerun, bracket, Latin square, CRITERIA,
    competitors, REFINE #2).

### 2026-11-13 UTC --- Claude (Claude Code): PR #121 architecture and evidence audit (for review)

-   **What:** PR #120 merged; per `docs/handoff/PR120_Capacity_State_Result_Review_and_PR121_Audit_Assignment.md`,
    produced `docs/ARCHITECTURE_EVIDENCE_AUDIT_20261113.md` and `docs/audit-20261113-working-notes/` (five reviewer
    notes A to E plus the clean-build `ctest` log). Documentation only: no production code, test or bench file
    changed; no experiment run.
-   **Verification status:** reviewer-produced notes are labelled agent-produced. Items marked **[V]** in the report
    were re-checked by me by reading code or running a command; the rest are reviewer-reported with file:line. This does
    not satisfy the three-way process: QA verification of the **[V]** items and of the milestones is still needed.
-   **Tests:** clean build of `main` `23f4a0c` in a scratch dir (frozen `build-s6` untouched); `ctest` 47 of 49. `test_pilot`
    red by a stale assertion (known; the fix collides with the freeze gate). `test_intake` failed once under `ctest -j4`
    and passed 3 of 3 alone; cause undiagnosed.
-   **Findings:** no PostgreSQL persistence exists (baseline only); durability evidence is SIGKILL-only and a mid-log
    corruption in the last WAL segment is silently dropped (`storage.cpp:396-420`); batched and unbatched cross-shard
    requests can reorder (`shard.cpp:1470-1531`); no event concept and no follow-up resume timer; no NUMA binding in code
    (recorded only); no auth and the admin port binds `INADDR_ANY`; no CI; no `CRITERIA.md`.
-   **Correction to PR #120 reading:** the recvfrom ratio 0.81 to 0.82 is consistent with a window numerator over
    whole-process-life denominators (load phase included): 3.5 to 3.7 M non-window recvs against 3.57 M expected from the
    5 M load creates at about 1.4 frames/recv (the 1.4 is borrowed from anchor-run batching, not measured). It is not
    evidence of an observer effect; that question stays unresolved. Recorded as instrumentation issue T-1.
-   **Next action:** independent review. Recommended milestones M1, M2, M3 and the test-only slice M1-a are in the report;
    nothing is implemented. Authorization requests: M1-a; the freeze handling for `tests/test_pilot.py`; the T-1 driver
    fix; the event and ordering-contract decisions; `CRITERIA.md` (reviewer-owned).

### 2026-11-13 UTC --- Claude (Claude Code): PR #121 revision 2 after independent QA (for review; merge held)

-   **What:** per `docs/handoff/PR121_Audit_Review_QA_Required.md`, a fresh QA agent re-derived the audit's findings from code
    and by running programs, without seeing the audit's reasoning (it disclosed that a document-wide search showed it about
    25 lines of the audit; its Q2, Q3, Q4, Q8 may carry some anchoring). Evidence: `docs/audit-20261113-working-notes/qa/`.
    I re-ran or re-read the significant findings myself. Documentation only; no production code, test or bench change.
-   **Confirmed defects (reproduced by me):** D1 cross-shard overtaking, 200 of 200 in process, 0 of 200 with
    `batch_remote=false` (`shard.cpp:1470-1531`); D2 one flipped byte in the last WAL segment leaves 49 of 100 acknowledged
    records, exit 0, `torn_tails=1` never surfaced by `snc_server` (`storage.cpp:396-420`); D3 reused `client_id` gets
    `OK, replayed` for a request never run; D4 admin port (`tools/ha.h:38` via `snc_server.cpp:1040`) answers an
    unauthenticated `HEALTH` on the LAN address while the data port is loopback-only (state-changing verbs not exercised).
-   **Corrections:** my listener citation was wrong (`engine.cpp:1234` is the seed listener); the migration double-apply is
    narrowed to a plausible risk (`shard.cpp:564` replay check precedes `:568` serving check; q2 passes); `test_intake`
    "flaky" withdrawn (one unreproduced failure; load-slow); `test_pilot` is deterministic and stale.
-   **Roadmap:** minimal CI first (M1-0), confirmed defects before new functionality; M1 defects and durability, M2
    retry/migration/delivery semantics and application surface, M3 security and operability. No PostgreSQL dependency.
-   **Next action:** reviewer decision on merge. Not started: any implementation, PR #122.

### 2026-11-13 UTC --- Claude (Claude Code): PR #122 M1-0 minimal CI (for review)

-   **What:** per `docs/handoff/PR121_Audit_Final_Approval_PR122_M1-0.md`. `.github/workflows/ci.yml` (hosted
    ubuntu-24.04): `fast` = clean RelWithDebInfo build + `ctest -LE slow -j1` on every PR and push to main; `full` =
    whole suite `-j1` on main, nightly 07:17 UTC and on demand; JUnit and `LastTest.log` uploaded even on failure.
    `CMakeLists.txt`: label `slow` on the 9 tests of about a minute or more (no test removed or skipped).
    `tests/test_pilot.py`: the stale `go_record is None` assertion now asserts the committed GO state; the 4 test
    functions it masked run again. `docs/CI.md`. No production code, frozen artifact or result changed.
-   **Evidence:** `docs/ci-m1-0-evidence/` (7 runs, failing ones included). Hosted `-j nproc` failed once
    (`test_net_bench_rate` timing under contention) and local `-j4` once (`q5_catchup_race` port collision), hence
    serial. Hosted `-j1` fast tier 40/40 twice; local serial full suite 49/49 (1,736 s); deliberate regression
    branch red in 6 tests. Independent QA: no defects; its doc overstatement fixed.
-   **Freeze consequence (for decision):** after merge, `bench/pilot.py` refuses a real CP-1A pilot from main (three
    non-docs files changed after runner_commit 4250b32) until a new review and freeze. S6 already refused on main.
-   **Next action:** reviewer decision on PR #122. Not started: D1 to D4, sanitizer jobs, branch protection.

### 2026-11-14 UTC --- Claude (Claude Code): F1 q10 primary liveness, root cause and fix (for review)

-   **What:** per `docs/handoff/PR125_Diagnosis_Approval_F1_Assignment.md`. Root cause: pinned shard loops calling
    `sched_yield()` while file I/O is in flight starve the submitting CPU's `ksoftirqd` and ext4 DIO kworker on the
    hosted 7.0 kernels, so `RWF_DSYNC` WAL write completions do not arrive; q10's primary and standby share CPU 0 and
    stall together. Classification: **REFINE** of `RuntimeConfig::io_yield_us` (`docs/ROUTING.md`).
-   **What changed:** `src/native/runtime.cpp`, `include/snc/native_runtime.h` (new `io_block_after_us`, default
    1000): once the oldest in-flight op is that old, the periodic pause is a 1 µs sleep instead of `sched_yield`.
    New `tests/test_io_yield.cpp`. Docs: `docs/F1_Q10_LIVENESS_ROOT_CAUSE.md`, `docs/ROUTING.md`, `docs/STATUS.md`.
    No change to replication, witnesses, fencing, acks, checkpoint, any timeout or any existing test.
-   **Evidence:** hosted A/B (round 12) 20/100 failed with `sched_yield`, 0/100 with sleep; final code 0/200 on 10
    runners (round 16); local suite 50/50; durable throughput equal to main. Three independent QA reviews; their
    findings were re-checked and applied (doc section 6).
-   **Assumption changed:** the checkpoint was not the cause, but it does hold the server's main loop for its whole
    duration, so DEGRADE waits for a running checkpoint. Reported, not fixed.
-   **Next action:** reviewer decision. Not started: F2, F3, F4, the checkpoint/main-loop decoupling, an R640 re-measure.

### 2026-11-14 UTC --- Claude (Claude Code): checkpoint failover blocking (for review)

-   **What:** per cody's go after the PR #126 review. `snc_server` ran each periodic `Engine::checkpoint()` on the
    main loop that also asks the witnesses for DEGRADE, so a standby lost mid-checkpoint was granted away only when
    the checkpoint ended. Classification: **REFINE** (where `snc_server` runs the checkpoint).
-   **What changed:** `tools/snc_server.cpp`: the checkpoint runs on its own thread; one at a time, scheduled from
    the end of the last; joined before the engine stops. Test hook `DEBUG CKPT-HOLD commit|sync 1|0`. New
    `tests/test_ckpt_failover.py` (fast tier). Docs: `docs/CHECKPOINT_FAILOVER.md`, `docs/ENGINE_LIFECYCLE.md`
    section 10, `docs/STATUS.md`. No engine, replication, witness, fencing or checkpoint code changed.
-   **Evidence:** with a held checkpoint, no grant in 20 s before; grant in 0.55 s after, writes acknowledged and
    READY proven while still held. Local suite 51/51. Two independent QA reviews: no defect; their fixes applied.
    Hosted full suite 50/51: `test_migrate` failed, as on main's nightly. A hosted A/B of `test_migrate`
    (240 runs, F1 pause off/on) shows it flaky in both arms; not caused by this change; reported, not fixed.
-   **Assumption changed:** checkpoints and the witness exchange now run concurrently; `control_mu_` alone orders
    checkpoint and promotion. A promotion still waits for the standby's own running checkpoint (by design, S3.3).
-   **Next action:** reviewer decision. Not started: F2, F3, F4, `test_migrate` hosted flake, checkpoint
    abandonment for faster promotion.


### 2026-11-15 UTC --- Claude (Claude Code): test_migrate hosted failures, root cause and fix (for review)

-   **What:** per cody's assignment after PR #127 (F1 discipline). Root cause: `test_migrate` ran 3 lanes of 4-node
    scenarios with the runtime's default placement, so 12 nodes pinned shard 0 to CPU 0 and shard 1 to CPU 1. On the
    hosted 7.0 kernels the CPUs' dio kworkers and `ksoftirqd` were runnable and ran 0.0 ms in 2 s, WAL writes stalled
    30 to 90 s, standbys stopped acknowledging, primaries blocked and left the node links as designed, and clients
    saw no answers for 60 s. Test infrastructure, not migration, delivery, reconnection or state transitions.
    Classification: **REFINE** of the harness; **KEEP** runtime placement for one node per host, F1, and protocols.
-   **What changed:** `tests/test_migrate.cpp` only: shards placed round the allowed CPUs by lane and node; default
    lanes from the CPU count (at most 4 pinned shard threads per CPU, 2 lanes on 4 CPUs); `check_spread` fails a
    scenario whose CPU runs more than an even share of its 8 shard threads. New `docs/TEST_MIGRATE_ROOT_CAUSE.md`,
    `docs/STATUS.md`. No product code, timeout or existing assertion changed.
-   **Evidence:** hosted on 12 runners: before 101/324 rounds failed (8/36 against 0/36 for the spread, paired);
    spread at 3 lanes 4/144; at 2 lanes 0/72; at 1 lane 0/36; final default 0/96. Both new checks fail on the old
    placement or lane count and pass on the new. Local suite 51/51. Diagnostic commits stay in the branch history.
    Three independent QA reviews; findings re-checked and applied (doc section 6).
-   **Assumption changed:** F1's pause is enough at 4 pinned shard threads per CPU, not at 6 or 12. Several SNC
    processes on one host without their own CPU lists stack on the same CPUs (risk R1, reported, not fixed). Back-to-back
    runs can also fill the host's conntrack table and fail on their own (R4, a separate defect, not fixed).
-   **Next action:** reviewer decision. Not started: R1 (runtime overlap warning or pause policy), R2 (Python
    multi-process tests' placement), R4 (test connection churn), F2, F3, F4.

### 2026-11-15 UTC --- Claude (Claude Code): test_migrate connection churn, measurement and guard (for review)

-   **What:** per cody's "Yes" to the slice recommended in the PR #128 review (R4). Every control request
    (`ha::ask`: witness polls, witness Paxos, nodes' control calls, the test's probe) opens and closes its own TCP
    connection; one `test_migrate` run opens 70k to 180k and leaves about 90k to 107k entries in a hosted conntrack
    table for 120 s. Classification: **REFINE** of the harness; **KEEP** the control protocol pending review;
    **RECONSIDER** (proposed, not started) one connection per control request at witness scale.
-   **What changed:** `tests/test_migrate.cpp` refuses, before any scenario, a run whose 2,000 entries per scenario
    do not fit in the host's table, with a message naming the count, size and need (`SNC_MIGRATE_CONNTRACK_DIR`
    for testing). Four ctest entries with fixture tables (`tests/fixtures/conntrack`). New
    `docs/TEST_MIGRATE_CONNECTION_CHURN.md`, `docs/STATUS.md`. No product code, timeout or assertion changed.
-   **Evidence:** hosted, 6 runners × 2: before, the third run back to back failed mid-scenario in 6 of 10 runs at
    262144 and a 50000 table failed 12/12; after, those are refused in 0 s (10/10, 12/12), runs that fit pass
    (24/24 plus 2/2 at 1048576), and no packet was dropped. The refusal tests fail on main's binary and pass on
    the new one. CI's single run fits with about 2.5× headroom (tests before it open under 1,000 connections).
    Three independent QA reviews: nothing blocking; findings re-checked and applied (doc section 6).
-   **Assumption changed:** the churn is a property of the control protocol, not of the test alone; a witness
    polls each group's primary every 100 ms with a fresh connection, so near 218 groups its polls alone would fill
    a default table on a host that tracks connections (inferred from the code, not measured).
-   **Next action:** reviewer decision; whether to design persistent control connections (C1). Not started:
    R1 multi-process CPU placement, R2, F2, F3, F4.

### 2026-11-15 UTC --- Claude (Claude Code): persistent control-plane connections, design (for review)

-   **What:** the slice the PR #129 review recommended (cody: a pasted review that recommends a slice is the go).
    Design only, `docs/CONTROL_CONNECTIONS_DESIGN.md` revision 2; authorizes no code. Classification:
    **RECONSIDER** (proposed) one TCP connection per control request; **KEEP** every verb, payload and fencing
    check; **REFINE** (proposed) `ha::ask` gains an opt-in pooled connection.
-   **What changed:** docs only (`docs/CONTROL_CONNECTIONS_DESIGN.md`, `docs/STATUS.md`, a correction note in
    `docs/TEST_MIGRATE_CONNECTION_CHURN.md` 2.1). Design: a per-connection `KEEP 1` handshake (nothing prefixed
    to a peer that has not confirmed it), `K <seq>` requests with the sequence echoed, one request at a time,
    RST close on any failure, `TCP_USER_TIMEOUT`, a read-only retry allowlist, per-lane pools that never block,
    a 5 s maximum age on health connections, LRU idle eviction on both servers, and a kill switch
    (`SNC_HA_KEEP=0`, `--no-keep`). Slices K0 (test probe only), K1, K2, K3; acceptance A1 to A8.
-   **Evidence:** every `ha::ask` counted in one untraced local `test_migrate` run (instrumentation not committed):
    125,695 calls in 49 s, of which the test's `MOVE INFO` probe made 101,811 (81%); an independent rerun
    reproduced it within 1.4%. This corrects the churn document's strace-based attribution. Three independent
    QA reviews of revision 1 found two blockers (mixed-version HEALTH misrouting; a witness cap refusing Paxos
    peers) and about ten gaps; all were checked in code and applied (design section 8).
-   **Assumption changed:** the hosted conntrack load is mostly the test's probe, not the product's control
    traffic; the product's steady-state churn is witness health polls and placement polls (inferred rates).
    New risk stated: a kept connection allows late delivery of a request after its caller gave up (4.5).
-   **Next action:** reviewer decision on the design, including the health-lane maximum-age trade (4.5); K0 and
    K1 not started.

### 2026-11-15 UTC --- Claude (Claude Code): control connections design revision 3 (for review)

-   **What:** cody's PR #130 review (`docs/handoff/PR130_Control_Connections_Review_Corrections.md`) approved
    the direction and required two corrections; revision 3 applies them. Docs only.
-   **What changed:** HEALTH, STATUS, PROMOTE, `ha/<group>` Paxos, readiness and start-time rejoin asks stay
    one-shot (no health lane, no 5 s window); handshakes never run on a request's path; one-shot admin
    deadlines unchanged. Timeouts are stated as ambiguous outcomes; RST and `TCP_USER_TIMEOUT` are hygiene,
    not guarantees; library retries only read-only verbs. A2, A3, A8 rewritten; K2 limited to placement,
    leases and migration.
-   **Evidence:** consistency checked in code (`watch` decides with `propose` on `ha/<group>`; `kReadMs` counts
    from accept for every connection; no witness active cap today). Three independent QA reviews of
    revision 3 found two blockers, both confirmed in code and fixed in revision 4 (design section 10):
    promotion runs PLACEMENT SYNC and LEASES TAKE (`Engine::promote`), so those and every Paxos request
    except the PLACEMENT GET handler's READ stay one-shot (a confirmation pass found the READ round inside
    `propose`), and the pool takes only a closed list of requests; and idle connections freed on EMFILE would
    have let a descriptor-exhausted node answer HEALTH, so today's EMFILE rule is kept.
-   **Assumption changed:** witness health polls are not reduced by this design and may remain the largest
    steady churn in deployments with many groups.
-   **Next action:** cody's final review of PR #130, including the added HEALTH-baseline step before K0
    (design section 6); K0 to K3 not started.

### 2026-11-15 UTC --- Claude (Claude Code): SNC-ADR-RUST-001 recorded (cody's decision)

-   **What:** cody asked that the accepted ADR "Rust-Native Production Architecture" be filed in the
    repository. Transcribed verbatim to `docs/adr/SNC-ADR-RUST-001.md`; `docs/STATUS.md` links it.
-   **Decision recorded:** production SNC designed natively in Rust; the C++ system becomes an
    independently maintained behavioral reference; parallel development with differential testing, not
    translation; the specification is authoritative; correctness before performance, with
    performance-aware architecture; justified `unsafe` needs a documented invariant and targeted
    verification.
-   **Assumption changed:** C++ is no longer the default long-term production implementation. Every agent
    should treat new C++ work as validation, correctness or reference maintenance (the ADR's Scope control).
-   **Not changed:** no Rust work is authorized yet. The ADR's Timing clause requires the architecture
    stabilization and a Rust readiness review first; the existing "no Rust rewrite until authorized" lines
    in this log and the STATUS scope freeze stand until then.
-   **Next action:** none from this entry; the HEALTH baseline slice (control connections, section 6)
    continues.

### 2026-11-15 UTC --- Claude (Claude Code): HEALTH baseline before K0 (for review)

-   **What:** the "Before K0: HEALTH baseline" slice of `docs/CONTROL_CONNECTIONS_DESIGN.md` section 6,
    authorized by cody's PR #130 final review. Results and method in `docs/HEALTH_BASELINE.md`, raw data in
    `bench/results/health-baseline-20261115/`.
-   **Code (KEEP, no request handling changed):** an `SNC_TRACE` line per `ha::ask` with a caller path
    (`ha::Caller`) and verb; `DEBUG ACCEPT-HOLD <ms>` behind `--debug-admin`; `adm_accept_fail` appended to
    HEALTH. Tests: `test_admin_loop` H1 and H2 (A6 in-process), new `test_health_baseline.py` (A2(a) and A2(b):
    SIGKILL, SIGSTOP, partition, accept hold, short hold, EMFILE; slow label).
-   **Evidence:** full suite 56/56 locally. 10 trials per scenario; every HA-path request kind seen and
    one-shot.
-   **Assumptions changed, put to review:** A2(b)'s detection bound `failover_ms + 2 x poll_ms` is too tight
    for main (measured up to 1276 ms against 1200 ms). The counter is a runtime trace, not a test-build
    option. `poll()` EINVAL below the poll set's descriptor count is a second silent admin-loop path
    (recorded, not fixed).
-   **Next action:** cody reviews. No persistent-connection work (K0 to K3) until then.

### 2026-11-15 UTC --- Claude (Claude Code): PR #132 review carried out (cody approved; K0 next)

-   **Review:** `docs/handoff/PR132_Health_Baseline_Review_Approval.md`. cody approved PR #132 with two
    decisions and one tracking item.
-   **Changed:**
    -   A2's single detection bound is split into measured behavior, regression tolerance and intended
        guarantee (`docs/CONTROL_CONNECTIONS_DESIGN.md` 5.1, REFINE).
    -   `ha::Caller` and `Adopt` do no work with tracing off (KEEP). There is a new `test_ha_caller` (off
        and on), and the overhead is measured in `docs/HEALTH_BASELINE.md`.
    -   Open item O1 (a resumed old primary reports `role=p` at its old term) is tracked for
        investigation.
-   **Next action:** K0 (test probe's kept connection, `ha::Conn`, admin-side keep, `--no-keep`). It must
    keep the 5.1 regression tolerance and pass independent QA, then stop for review. O1 is not started
    without cody's word.

### 2026-11-15 UTC --- Claude (Claude Code): R1 multi-process CPU placement review and D1 fix (for review)

-   **What:** the R1 review Codex asked for in the PR #128 review. `docs/CPU_PLACEMENT_R1.md`.
-   **Found:** shard threads and their `iou-wrk` workers are the only single-CPU threads; nothing but the
    catch-up reader is started from a shard thread. D1: that reader widened itself to CPUs `0..nprocs-1`,
    outside a `taskset` limit. P1 (several processes stack shard *i* on one CPU) confirmed; D2 (default shard
    count = host CPU count) found in QA. R2: 12 Python suites peak at 6 pinned shards per CPU on CPUs 0-1.
-   **Code (REFINE):** `Engine::start_` records its thread's CPUs; `Sender::Config::reader_cpus`,
    `repl::leave_shard_cpu`. Test `test_reader_placement` (test_replication) fails on main (exit 22), passes.
-   **Evidence:** strace before/after (`[0 1 2 3]` vs the taskset set) by this session and QA 3, including a
    promotion; 3 independent QA reviews, no blockers, findings resolved in section 6.
-   **Assumptions changed:** none for one node per host. Safety is not shown to be independent of placement
    (inferred only).
-   **Next action:** cody reviews. D2-a, R1-a/b/c and R2-a are proposals; none started without assignment.

### 2026-11-15 UTC --- Claude (Claude Code): K0, kept connections for the test probe (for review)

-   **What:** slice K0 of `docs/CONTROL_CONNECTIONS_DESIGN.md` section 6, authorized by cody's PR #132 review.
    Write-up in `docs/K0_TEST_PROBE.md`, raw A2 data in `bench/results/k0-20261115/`.
-   **Code (REFINE):** kept connections in `admin::Loop` (design 4.3) and `migrate::AdminServer`;
    `snc_server --no-keep`; six `adm_kept*` HEALTH counters appended; `ha::Conn` (design 4.1, 4.2) used only by
    test_migrate's probe and `node_info`; `SNC_HA_KEEP=0` kill switch. One-shot handling, HEALTH and the HA
    path unchanged.
-   **Tests:** `test_admin_loop` K1-K7 and C1-C7, keep-off ctest entries for test_admin_loop and test_migrate,
    `test_health_baseline.py` scenarios `kept` and `emfile_idle`.
-   **Evidence:** A2 10 trials, every scenario within the 5.1 tolerance; independent three-way QA, no blocking
    findings, fixes applied; full suite 60/60 with keep on and 60/60 with `SNC_HA_KEEP=0`; test_migrate answered one-shot connections 106,152 to 11,517.
-   **Assumptions changed, put to review:** main's recorded EMFILE baseline was inflated by a descriptor-hole
    flaw in the harness (fixed; main rerun 1028-1056 ms detection). Deviations: `NO keep full` at twice the idle
    cap, the read-only resend shipped in K0, sequence numbers per `ha::Conn`.
-   **Next action:** cody reviews. K1 and O1 not started.


### 2026-11-15 UTC --- Claude (Claude Code): PR #134 review carried out (cody approved K0)

-   **Review:** `docs/handoff/PR134_K0_Review_Approval.md`. K0 approved for merge, no corrections; the EMFILE
    baseline correction rides with it.
-   **Next action:** none in this slice. K1 is not started: it waits until the shard-count work (D3 to D5, its
    own thread) is resolved or isolated, then for cody's explicit go.

### 2026-11-15 UTC --- Claude (Claude Code): D2-a default shard count (approved, PR #135)

-   **What:** D2-a, assigned by cody's PR #133 review (`docs/handoff/PR133_CPU_Placement_Review_Approval.md`).
    `docs/CPU_PLACEMENT_R1.md` section 7.
-   **Code (REFINE):** `tools/snc_server.cpp` default `n_shards` = `CPU_COUNT(sched_getaffinity)`, not
    `hardware_concurrency()`; logged fallback. `--shards`/`--cpus` unchanged. Test `test_default_shards`
    (fails before: `shards=4` under one CPU of 4; passes; exit 77 skip under 2 CPUs).
-   **Evidence:** fast suite locally; 3 independent QA reviews, no blockers; QA 3 remapped 4->1->2->4 with no
    data lost and checked replication and seeding end to end.
-   **Assumptions changed:** a node started without `--shards` now depends on its CPU set. Deployments should
    pass `--shards`. Cluster/control members and primary/standby pairs relying on the default can mismatch.
-   **Next action:** cody reviews. D3, D4, D5 and R1-a/b/c, R2-a are proposals; none started.

### 2026-11-15 UTC --- Claude (Claude Code): D3 cluster member shard count (for review)

-   **What:** D3, Priority 1 of cody's PR #134/#135 review (`docs/handoff/PR135_D2a_Default_Shards_Review_Approval.md`).
    Write-up `docs/SHARD_COUNT_D3.md`. Dependency check first: D3 needs neither D4 nor D5; D4 and D5 are
    independent; order D3, D4, D5.
-   **Code (REFINE):** `tools/snc_server.cpp` resolves the shard count after `--control`; in cluster mode the
    group's count is the default and any other is refused (exit 2), as is an out-of-range `--group`/`--member`.
    `Engine::recover` refuses, before writing anything, a cluster member's directory with another shard count
    (no silent remap), and again after a seed. Standalone behavior and on-disk format unchanged.
-   **Tests:** `test_cluster_shards` K1-K7 (fails on d605cdf at K1 with an abort; passes), restart and
    mismatched-affinity cases included; `test_default_shards` harness pipe fix.
-   **Evidence:** fast suite and the cluster/HA slow tests locally; 3 independent QA reviews, no blockers,
    findings resolved (section 7).
-   **Assumptions changed:** the group's shard count is authoritative for a member at start, and its
    directory is never converted by a start. Residual risks in section 8.
-   **Next action:** cody reviews. D4, D5, K1 and R1-a/b/c, R2-a not started.

### 2026-11-15 UTC --- Claude (Claude Code): PR #136 review carried out (cody approved D3)

-   **Review:** `docs/handoff/PR136_D3_Cluster_Shards_Review_Approval.md`. D3 approved for merge, provided full
    CI passes; merged only after it did.
-   **Next action:** D4 (controlled startup errors) as its own slice, PR, stop for review; then D5. K1 stays
    unstarted and separate.

### 2026-11-16 UTC --- Claude (Claude Code): SNC-AFR-001 Phase 1, inventory and critical findings (for review)

-   **What:** Phase 1 of cody's architecture foundation review (SNC-AFR-001, five amendments accepted; Codex
    approved Handoff 1, `docs/handoff/AFR001_Handoff1_Codex_Review.md`). `docs/AFR_001_INVENTORY.md`
    (Deliverable 1 plus immediately critical findings); evidence in `docs/afr-001-working-notes/`.
-   **Code:** none. Docs only. New IDs use the `AFR-` prefix; older IDs are cited with their source document.
-   **Found:** audit-D1 to D4 still open at `24006ee`. Critical: AFR-F-01 (WAL damage loses acknowledged writes
    silently, wider than audit-D2: segment deleted when its first record is damaged, zeroed block and unknown
    record type truncate with no trace, LSN reuse) and AFR-F-02 (unauthenticated ports wider than audit-D4:
    `AUDIT PATH` file truncation, forged Paxos `COMMIT` persisted, replication receiver takeover). High:
    AFR-F-03 dedup not bound to the request and wall-clock expiry (double apply reproduced), AFR-F-04 authority is
    an in-memory belief (shared cause of stale reads, O1 and non-durable fencing; two acknowledging primaries
    reproduced after a restart without witnesses), AFR-F-05 unbounded standby receive. AFR-F-07: no accepted
    specification exists; the v0.1 spec is located (Claude Doc, revision 22) and imported with a provenance header as historical design input, byline redacted (cody), `docs/spec/`.
-   **Evidence:** four bounded reviewers, author re-read of every critical finding, two QA agents not shown the
    notes (QA1 P1-P8, QA2 N1-N9). Experiments on loopback, scratch dirs only.
-   **Assumptions changed:** "acknowledged durable writes survive restart" holds only for undamaged media; "the
    admin port is only a lab convenience" is wrong for any LAN deployment.
-   **Next action:** STOP for cody and Codex review. AFR-S-1 to S-3 and experiments E-01 to E-03 are proposals; none
    started. Phase 2 not started. Isolated from D3-D5 and K1.

### 2026-11-16 UTC --- Claude (Claude Code): PR #138 approved (SNC-AFR-001 Phase 1)

-   **Review:** `docs/handoff/PR138_AFR001_Phase1_Codex_Approval.md`. Codex approved PR #138 for merge, subject to
    normal checks; the v0.1 specification is imported with the byline redacted.
-   **Next action:** none until cody's explicit go. Codex recommends the architectural guarantees review (Phase 2)
    next; it is not authorized yet, and neither are AFR-S-1 to S-3.

### 2026-11-16 UTC --- Claude (Claude Code): SNC-AFR-001 Phase 2, Guarantees Specification (proposed)

-   **Authorization:** cody authorized Phase 2 after PR #138 merged (`2fb029c`). Codex's planning note (relayed by
    cody) set three milestones: inventory accepted, then the guarantees specification with rulings on known
    defects, then Rust readiness as a later decision gate. Not every C++ defect must be fixed before Rust; each
    critical defect is classified, tied to a guarantee and a verification strategy, and marked as an immediate
    C++ fix only when it compromises C++ as the testing reference.
-   **Output:** `docs/SNC_GUARANTEES.md` (PROPOSED). It contains:
    -   AFR-G-01 to 63, each with a C++ status, evidence and a differential-testing class;
    -   AFR-R-01 to 32, proposed rulings with owner disposition left blank;
    -   section 13.1, the C++ treatment of each ruling: FIX-IN-C++, KNOWN-VIOLATION or EXPERIMENT FIRST;
    -   section 13.2, which decisions are ready to stabilize and which are not;
    -   AFR-D-01 to 15, decisions needed before Rust crate design.
    The handoff is `docs/handoff/AFR001_Phase2_Handoff_To_Codex.md`.
-   **Verification:** two independent verifiers, plus the author's re-check of every corrected citation (section 17).
-   **Next action:** STOP for cody's and Codex's review. No C++ slice is started (the proposed FIX-IN-C++ slices
    each need their own go). This work is isolated from D3-D5, K1 and the port-exposure thread.

### 2026-11-16 UTC --- Claude (Claude Code): PR #139 revision 1 (Codex's Phase 2 review)

-   **Review:** `docs/handoff/PR139_AFR001_Phase2_Codex_Review.md`. Codex approved the documentation as PROPOSED
    and held acceptance pending nine refinements.
-   **What:** a focused revision of `docs/SNC_GUARANTEES.md`, recorded in section 17, "Revision 1":
    -   G-14 is split into detection and the acknowledgement boundary;
    -   R-05 waits for AFR-D-05 and AFR-D-06;
    -   the recommendations for AFR-D-01 and AFR-D-03 are withdrawn and replaced by what each must specify
        (sections 14.1 and 14.2);
    -   G-09 is split into three properties;
    -   G-11 and G-12 now cover the requested versus the achieved class;
    -   authentication, cluster identity (new G-64), authorization and resource exhaustion are separate clauses;
    -   section 15 gives an oracle per clause group and four coverage outcomes;
    -   section 16 adds three separate decisions.
-   **Next action:** STOP for review. Owner dispositions remain pending. No slice is started.

### 2026-11-16 UTC --- Claude (Claude Code): core decisions D-01/D-02/D-03 for owner review (proposed)

-   **Trigger:** Codex's PR #139 final review (`docs/handoff/PR139_AFR001_Phase2_Codex_Final_Approval.md`). PR #139
    merged as `15d3cf4`. The history-checker carry-forward is recorded in `SNC_GUARANTEES.md` section 15.
-   **Output:** `docs/AFR_001_CORE_DECISIONS.md`. The authority model, durability boundary and group model are
    evaluated together, and section 7 compares them with prior art from primary sources, as cody asked. The
    recommendations are:
    -   an in-sync set under a versioned witness group record;
    -   term-scoped leases from every set member, with grace rules;
    -   (term, LSN) log positions, with the end of the log decided by the new primary.
-   **Verification:** an independent verifier. All three of its blockers were fixed: lease hand-off, stall and
    suspend, and the migration rule.
-   **Next action:** STOP for cody's and Codex's review. Experiments X-1 to X-3 are proposals and none is
    started. Nothing is accepted, and no code is authorized.

### 2026-11-16 --- SNC-AFR-001 safety analysis for D-01/D-02/D-03 (docs only)

-   **Trigger:** Codex's review of PRs #140 and #141 (`docs/handoff/PR140_141_Codex_Review.md`). PR #140 was approved
    for documentation merge only, and a focused safety analysis is required before final acceptance.
-   **Output:** `docs/AFR_001_SAFETY_ANALYSIS.md`. It sets out the protocol as rules R1-R9 and walks each hand-off
    case as a concrete interleaving, giving every case a verdict of PREVENTED or UNRESOLVED. It also covers:
    -   Claim D, labelled as inference throughout;
    -   single-copy windows and the limits of G-14(b);
    -   the dependencies and proposed acceptance criteria for X-1 to X-3;
    -   a TLA+ validation plan.

    It also records cody's engineering principle (`docs/ENGINEERING_PRINCIPLES.md`).
-   **Verification:** an independent adversarial review. It broke the first draft with two blockers, B1 (a lost
    reply to a grow, then a promotion) and B2 (a fast double promotion), plus three major defects M1, M2 and M4.
    All five are fixed by rules R1, R2/R3, R6, R9 and the lease from A.

    Case 5c (operator promotion outside S while S has two or more members) remains UNRESOLVED. The amendment to
    `AFR_001_CORE_DECISIONS.md` section 5.1 (take the lease from A, not S) is noted in the analysis and has not
    been applied.
-   **Next action:** STOP for cody's and Codex's review. The owner still has to decide the default for m, the
    single-copy reporting, R8 or unbounded degraded mode, and the X-1 to X-3 thresholds. No code and no
    experiments are authorized.

### 2026-11-16 --- SNC-AFR-001 safety analysis Revision 2 and TLA+ models (docs only)

-   **Trigger:** Codex's review of PR #142 (`docs/handoff/PR142_Safety_Analysis_Codex_Review.md`): CHANGES REQUIRED
    on R3 grantor restart, the R8 witness lease, single-copy windows and R6 reconciliation, plus a TLA+ model.
-   **Output:**
    -   `docs/AFR_001_SAFETY_ANALYSIS.md` Revision 2: R3 is `learned + W`; R8 has W1, the linearization point and the
        lease-expiry barrier; admission is separated from preservation; R6.0-R6.6 with invariants I1-I5. KIP-279 and
        KIP-101 were opened and quoted.
    -   `spec/tla/`: `Authority.tla` (Claim L) and `Log.tla` (Claim D), with a switch per fix. Results, bounds,
        traces and modelling limits are in `spec/tla/RESULTS.md`.
-   **Verification:** an independent adversarial QA (one blocker, three major findings, all fixed) and TLC.
    -   TLC found two defects in the draft, T1 (checkpoint during a pending truncation intent) and T2 (a replaced
        primary dropping a member after a read at a higher term). Both are fixed.
    -   Every fix switched off reproduces its failure, except M1 (KIP-101 single answer), which is not reproduced
        at these bounds.
    -   The fixed Log model passes exhaustively. The fixed Authority model passes exhaustively one scenario at a
        time at small bounds. Degraded mode and the all-scenario configuration did not complete.
    -   Case 5c remains UNRESOLVED, and TLC confirms the counterexample.
-   **Next action:** STOP for cody's and Codex's review. D-01/D-02/D-03 are not accepted, and no implementation is
    authorized.

### 2026-11-17 --- SNC-AFR-001 promotion during reconciliation, R9-A..E, cross-protocol model (docs and models only)

-   **Trigger:** Codex's review of #151/#152 (`docs/handoff/PR151_152_Codex_Review.md`). #152 merged `3ddd0d5`.
-   **Output:** R9-A..E in `docs/AFR_001_SAFETY_ANALYSIS.md`, G-30 rewritten; S2′/R6.3′/P6′ in
    `docs/AFR_001_PROMOTION_DURING_RECON.md` (also P6/S2 and R2′ rules 2, 4 in R2C); G-15, G-35, G-48, G-55, D-02,
    D-06 rows; `spec/tla/PromoteRecon.tla`, preregistered in `2017cbe` before any run.
-   **Result:** X1, X2 PASS; MQ, MD, MR, MB, MW, MP violated as expected; MQa no violation; P1 self re-promotion
    reachable; MS not shown. X1 found a checkpoint/reply race (fixed). Aborted first launches and rerun-budget
    overrun disclosed.
-   **QA:** three-way review: 2 blockers (late/duplicate same-term reply after restart; pending intent from an
    older term across an intermediate primary) fixed in text only, NOT model-checked; majors fixed in text.
-   **Next action:** STOP for Codex and cody: decide on one more focused, preregistered model step, the freeze
    order, and standby reads of unacknowledged data. Nothing frozen, no implementation.

### 2026-11-17 --- SNC-AFR-001 R2′ bounded model validation (models and docs only)

-   **Trigger:** cody's direction of 2026-11-17 (`docs/handoff/PR149_150_Owner_Direction.md`): bounded R2 TLA+, at
    most eight runs of two hours, no R640. PR #150 merged as PROPOSED (`e102d02`).
-   **Output:** `R2p`, `InitAll` and rule switches in `spec/tla/Log.tla` and `Combined.tla` (old behaviour when off);
    `spec/tla/RESULTS.md` section 9; `docs/AFR_001_R2_AND_SINGLE_COPY.md` 2.5.
-   **Result:** V1, V2, V3 PASS, exhaustive. M1 (no rule 3) and M4 (no rule 4) violated, so both rules are
    necessary. M2, M2b (no rule 2) and M3 (KIP-101) found nothing; they do not discriminate. One V2 launch was
    lost to a container restart and rerun (disclosed).
-   **Open:** rule 2 argued only; self re-promotion not shown reachable; M4 shows operator promotion inside S can
    apply a stale truncation intent after acknowledging (P6/S2 addition proposed, unverified); D-02 dependencies.
-   **Next action:** STOP for cody and Codex. R2′ not frozen; no implementation, no further runs.

### 2026-11-16 --- SNC-AFR-001 owner decisions recorded; R2 and single-copy recovery (docs only)

-   **Trigger:** cody's owner decisions on PR #148 (`docs/handoff/PR148_Owner_Decisions.md`, verbatim). PR #148 merged
    as `80377e5`. X-2 preregistration and the R9 model are handled in separate PRs.
-   **Output:**
    -   Decisions recorded in `docs/SNC_GUARANTEES.md` (G-11, G-12 with [ACCEPTED] markers; D-01, D-02, D-03 rows;
        section 14.3), `docs/AFR_001_CORE_DECISIONS.md` and `docs/AFR_001_SAFETY_ANALYSIS.md` headers.
    -   `docs/AFR_001_R2_AND_SINGLE_COPY.md`: R2 comparison (recommends verified survivors, R2′, frozen only after a
        bounded model run), E1-E11 replaced by P1-P7 and S1-S5, single-copy recovery (standalone: LSN reservation;
        degraded group: re-promotion to `t+1`, needs cody's ruling).
-   **QA:** 8 major and 6 minor findings, fixed. The fixed text has not been re-reviewed. Nothing model-checked.
-   **Next:** STOP for cody. No implementation, no model runs, no R640 runs authorized.

### 2026-11-16 --- SNC-AFR-001 owner-decision package (docs only)

-   **Trigger:** Codex's review of PR #147 (`docs/handoff/PR147_Guarantee_Fixes_Codex_Review.md`): approved as
    PROPOSED contracts and evidence; prepare a concise owner-decision package; QA the corrected #147 text. PR #147
    merged as `747bfcf`.
-   **Output:**
    -   `docs/AFR_001_OWNER_DECISION_PACKAGE.md`. It recommends conditional acceptance of D-01 and D-03, `m = 2` by
        default, D-02 kept on HOLD, and authorizing only X-2's preregistration. It lists the Rust design blockers
        and Codex's obligations.
    -   Fixes from the independent QA of the #147 text, in `docs/SNC_GUARANTEES.md` (G-14(a), G-15, G-30, G-46,
        G-48, the fault table), `docs/AFR_001_SAFETY_ANALYSIS.md` (H, R9) and `spec/tla/RESULTS.md` section 8.
-   **QA:** #147 text: 6 major and 5 minor findings, fixed. Package: 2 blockers, 8 majors and 4 minors, fixed. The
    fixed text has not been re-reviewed.
-   **Open:** a restarted sole copy (single node, or a degraded group's primary) has no specified way to resume.
    R9's new clauses are not modelled.
-   **Not recorded as approved:** D-01, D-03, `m = 2`. They are cody's decisions.
-   **Next action:** STOP for cody's decision. No X-2, implementation or model runs.

### 2026-11-16 --- SNC-AFR-001 guarantee wording fixes and (term, LSN) history invariant

-   **Trigger:** Codex's review of PR #146 (`docs/handoff/PR146_Acceptance_Review_Codex_Review.md`): approve as a
    proposed decision record, do not freeze yet; make the five wording corrections and the G-15 clarification in the
    Guarantees Specification; require a history-sensitive `(term, LSN)` check. PR #146 merged as `031a75f`.
-   **Output:**
    -   `docs/SNC_GUARANTEES.md`: AFR-G-14(a), G-15, G-30, G-35, G-46 and G-48 reworded.
    -   `docs/AFR_001_SAFETY_ANALYSIS.md`: R6.4 (refuse on a damaged term history), R6.6, R9 (no degrade, no
        removal, no acknowledgement without a standby whose lease may be valid), and the H durability note.
    -   `spec/tla/Log.tla`: `HistoryUnique` is added to `Safety`.
    -   `spec/tla/RESULTS.md` section 8.
-   **Results (bounded):** `HistoryUnique` passes at both completed Log bounds. Without R6.0 it fails at depth 4,
    and with one node `EntryUnique` cannot see that failure. The torn-tail path of G-15 is not modelled. How a node
    without replicas takes a new term is OPEN.
-   **QA:** independent QA reported 3 blockers, 5 majors and 3 minors; all were addressed. The corrected text was
    not re-reviewed.
-   **Not done (cody's decisions):** conditional acceptance of D-01 and D-03; `m = 2` as the default.
-   **Next action:** STOP for cody's and Codex's review. No implementation is authorized.

### 2026-11-16 --- SNC-AFR-001 protocol-acceptance review (docs only)

-   **Trigger:** Codex's review of PR #145 (`docs/handoff/PR145_Model_Composition_Codex_Review.md`, partial: the
    decision header was not received). PR #145 merged as `a78e0cb`. Codex: stop expanding the verification
    documents; run a bounded protocol-acceptance review.
-   **Output:** `docs/AFR_001_PROTOCOL_ACCEPTANCE_REVIEW.md` (PROPOSED). It sorts R1-R9, Claims L and D, the
    guarantees AFR-D-01 to AFR-D-03 unlock, and Codex's open items into freeze / freeze with an assumption / fix the
    text / experiment / bounded model / out of contract, from merged evidence only. No new modelling or runs.
-   **Findings:**
    -   Five wording fixes before freezing: G-15 identity is `(term, LSN)`; R9 lacks the rule G-30 needs (no
        degrade while a standby lease is live; the C++ already refuses, neither model enforces it); R6.4 must
        refuse, not reseed, on a damaged term history (G-14(a)); G-35 must name write loss on R7 outside S; G-46
        needs a clock that counts through suspend.
    -   X-2 gates AFR-D-02 and G-14(b).
    -   A2 closed by a bounded argument; A7 and A9 move to AFR-D-13; eight runs did not finish (recorded gaps).
    -   Independent QA: 13 findings, 12 confirmed and corrected, 1 partly rejected (section 7).
-   **Next action:** STOP for cody's and Codex's review. D-01/D-02/D-03 are not accepted, and no implementation is
    authorized.

### 2026-11-16 --- SNC-AFR-001 model composition (docs and models only)

-   **Trigger:** Codex's review of PR #144 (`docs/handoff/PR144_Closure_Codex_Review.md`); PR #144 merged as a
    PROPOSED / PARTIAL VERIFICATION checkpoint (`41a14cd`).
-   **Output:** `docs/AFR_001_MODEL_COMPOSITION.md`; `StaleAuthBounded` in `Authority.tla` and `Combined.tla`;
    competing promotions (`Compete`) in `Authority.tla`; fencing-guard mutations and operator promotion switches in
    `Combined.tla`; `spec/tla/RESULTS.md` section 7.
-   **Results (bounded):** Codex concern 3: "Auth only at R's term" fails by design; `StaleAuthBounded` holds in
    both authority models in every completed run. Removing a stale-node term guard breaks `Safety` or
    `OneAuthority`, except `Ship`/`AddA` (implied by positioning); `Current`'s and W1's term checks matter only
    with operator promotion (the QA caught the first draft calling W1's redundant). Competing promotions pass.
    Open: A2 not proven sound, A7-A9 unchecked, no refinement mapping, concerns 2 and 4 unchanged.
-   **Next action:** STOP for cody's and Codex's review. D-01/D-02/D-03 are not accepted, and no implementation is
    authorized.

### 2026-11-16 --- SNC-AFR-001 formal-verification closure (docs and models only)

-   **Trigger:** Codex's review of PR #142 Revision 2 (`docs/handoff/PR142_Revision2_Codex_Review.md`): approve the
    docs merge (done, `4d12cbb`), then a closure phase on 5c, R3's simplified rule and a combined model.
-   **Output:** `docs/AFR_001_VERIFICATION_CLOSURE.md`; `spec/tla/Combined.tla` (new); `Authority.tla` rewritten
    with countdown timers and `R3Lemma`; `Log.tla` fixed and given `KeepS`; R7 and the 5c row in
    `docs/AFR_001_SAFETY_ANALYSIS.md`; `spec/tla/RESULTS.md` rewritten.
-   **Disclosure:** the merged `Log.tla` froze `inh` and `pack` in `Learn`, so nodes with non-empty logs never
    learned. Revision 2 Log results covered less than claimed. Fixed and rerun.
-   **Results (bounded):** the combined model passes exhaustively at MaxTerm 3; its mutations for the barrier,
    "caught up" and the drop check are caught, and dropping the lease check on acks is not (within that model,
    which has no operator promotion). 5c is forbidden by gating R7 on confirmed fencing plus a boot read, in line
    with every system checked; the QA found the returning-fenced-member hole that the boot read closes. M1 is
    distinguished under a relaxed R2. R3Lemma holds in every completed Authority run. **No all-scenario Authority
    run with restarts and fencing completed.**
-   **Review:** Codex (`docs/handoff/PR144_Closure_Codex_Review.md`, tail only): merge as a docs-and-model
    checkpoint with status PROPOSED / PARTIAL VERIFICATION; remaining proof obligations in the closure doc section
    6. Next: verify that the split between Authority, Log and Combined preserves the intended safety properties.
-   **Next action:** STOP for cody's and Codex's review. D-01/D-02/D-03 are not accepted, and no implementation is
    authorized.

### 2026-11-15 UTC --- Claude (Claude Code): D4 controlled startup errors (for review)

-   **What:** D4, assigned by cody's PR #136 review. Write-up `docs/STARTUP_ERRORS_D4.md`.
-   **Code (REFINE):** `tools/snc_server.cpp` only. `parse_cluster` and the `Engine` constructor run inside
    `try` (invalid_argument exits 2 `refused:`, other exceptions exit 1 `not started:`); `parse_uuid` needs
    32 hex digits; `--shards` and a default count above 256 exit 2. No accepted configuration changes.
-   **Tests:** `test_startup_errors` E1-E6 (fails on 88c2f15 at E1 with an abort; passes).
-   **Evidence:** fast suite locally; 3 independent QA reviews, no blockers, findings resolved (section 6).
-   **Assumptions changed:** none for accepted configurations. A `--space-uuid` with `0x`, `+` or
    whitespace is now refused (it was misread).
-   **Next action:** cody reviews. D4-b, D4-c, D5 and K1 not started.

### 2026-11-16 UTC --- Claude (Claude Code): PR #137 review carried out (Codex: conditional approval) and x7

-   **Review:** `docs/handoff/PR137_D4_Startup_Errors_Review_Approval.md`. Merge once the x7 CI
    investigation is resolved and the full suite passes.
-   **x7:** reproduced deterministically (`tests/probe_x7_not_ready.py`): a primary killed while its group
    has NOT READY on record (a DEGRADE after a late standby ack) is correctly not replaced; x7 kills at a
    fixed time without checking READY. A test race, not #137's (startup path only). Test fix and CI log
    artifacts proposed, not started.
-   **Next action:** merge #137 on green full CI, then stop. No D5 or other work until cody's go; Codex
    recommends the architectural guarantees review first. Subagents: Opus or Sonnet only.

### 2026-11-16 UTC --- Claude (Claude Code): AFR-S-2 listener exposure (for review)

-   **What:** the interim mitigation of AFR-F-02 (audit-D4), slice AFR-S-2 of `docs/AFR_001_INVENTORY.md`, started
    on cody's go ("close the open ports first"). Write-up `docs/LISTENER_EXPOSURE.md`.
-   **Code (REFINE):** one bind address per process, `--host`, default `127.0.0.1`, for every `snc_server`
    listener (data, admin, seed, node links, standby replication unless `--standby-host`); new `snc_witness
    --host`; `ha::listen_on` takes the host. The `--control` fallback to `0.0.0.0` is removed. A cluster member
    or replicated witness whose own map/peers address is not loopback is refused (exit 2) without `--host`.
    `AUDIT NAME` writes only a plain file name inside the new `--audit-dir` (O_NOFOLLOW, regular files only;
    never the data directory). No wire or on-disk format change.
-   **Tests:** `test_listen_exposure` L1-L5 (fails on 63cf6d7: listeners on `0.0.0.0`, `AUDIT /path` truncated
    the file, the non-loopback member started); lab and `test_baseline_move` callers updated.
-   **Assumptions changed:** a process started without `--host` is reachable only from its own machine.
    Multi-machine launches must pass `--host` (lab.py does). Authentication, PROMOTE guard, forged COMMIT and
    replication Hello stay open for the guarantees spec (section 6 of the write-up).
-   **Next action:** cody and Codex review. Nothing else in AFR-F-02 started.

### 2026-11-16 UTC --- Claude (Claude Code): PR #141 conditions met (Codex conditional approval)

-   **Review:** `docs/handoff/PR141_Listener_Exposure_Review_Conditional.md`.
-   **Evidence at a12f4c1:** full suite 63/63 (`ctest -j1`); `test_xnode_proc` x9 against D.1 33f7c6d passes; CI
    fast green. Rerun after merging main (PR #140, PR #137 D4) at e5c9561: 64/64, x9 pass, CI fast green. Authentication, authorization and cluster identity stay open for AFR-D-07.
-   **Next action:** merge, then stop. No further architectural implementation from this approval.

### 2026-11-16 UTC --- Claude (Claude Code): Codex's final review of #137 and #141 filed; x7 tracked

-   **Review:** `docs/handoff/PR137_141_Codex_Final_Review.md`. #137 conditional (merge once the final-head
    CI suite is green); #141 approved.
-   **Condition check:** met. Full suite run 43793041721 on 5010bec (#137's final head): fast 53/53 and full
    63/63, completed 03:06:12Z; #137 merged 03:06:36Z as e1594bd, whose second parent is 5010bec.
-   **Tracked, not started:** T-X7 (x7 test-readiness race), T-X7B (x7b liveness), test tooling
    (`docs/STATUS.md`). D4-b, D4-c, D5 not started. All wait for cody's go.


### 2026-11-16 UTC --- Claude (Claude Code): X-2 durability-boundary preregistration (for owner review, NOT RUN)

-   **Authority:** cody's owner decision on PR #148, section 4: preregistration of X-2 only, no R640 run. AFR-D-02
    stays on HOLD.
-   **What:** `docs/X2_PREREG.md`, revision 1, docs only. It defines:
    - arms: today's path (B0, twice for A/A), zero-filled control B1, nonce frames F, watermark serial and
      pipelined (WS, WP), both combined, and latency and throughput positive controls;
    - R640 guards on manifest e and the persistent SSD identity;
    - 6 workloads (QD1, open loop at 50% and 80%, closed loop), 12 paired randomized blocks over 2 boots;
    - a 95% t-interval on block log-ratios, with WITHIN, OVER and UNRESOLVED verdicts (T = 10% PROPOSED, not
      approved);
    - an offline fault matrix (C1-C15) with expected results fixed in advance, under a common fail-closed recovery
      rule R0.

    An independent adversarial review found 2 blocking and 11 major issues in the first draft; all were applied
    (section 12). Section 13 lists the open points.
-   **Next action:** cody reviews and sets T. The harness, the offline correctness run and the R640 run each need
    their own go.

### 2026-11-17 UTC --- Claude (Claude Code): X-2 preregistration revision 2, owner thresholds and final QA

-   **Owner direction (cody, 2026-11-17 00:16 UTC, on PRs #149 and #150), sections 4-6:**
    - provisional limits: at most a 10% throughput reduction and at most a 10% increase in p99 acknowledgement
      latency;
    - inconclusive results are reported UNRESOLVED, and thresholds are never adjusted after results;
    - silent loss under a covered fault disqualifies a mechanism, regardless of performance;
    - PR #149 is the planning baseline, subject to final QA;
    - blktrace is not authorized.
-   **What:** `docs/X2_PREREG.md` revision 2 records these rules, and no rule depends on blktrace. The final
    independent QA found 3 blocking and 8 major issues, all applied (section 12.2):
    - misdirected-write cases (C16), where a same-device watermark alone is expected to fail;
    - W-arm recovery that never refuses above the watermark;
    - spare misses counted as cost, not INCOMPLETE;
    - "covers" also requires zero false refusals;
    - F arms judged against both B0 and B1;
    - VOID and INCOMPLETE reported as UNRESOLVED.
-   **Next action:** none authorized. The harness, the offline correctness run and the R640 benchmark are separate
    owner gates.

### 2026-11-17 UTC --- Claude (Claude Code): R9 standby read leases, targeted model check (models and docs only)

-   **Trigger:** cody's decision record on PR #148, section 6 (`docs/handoff/PR148_Owner_Decisions.md`): targeted
    TLA+ model of R9 only, bounded, mutation tests, independent review before R9 is frozen.
-   **Output:** `spec/tla/StandbyLease.tla` (Combined.tla plus standby leases, apply order, acks in flight, fencing,
    a drift mutation), `spec/tla/StandbyLease.cfg` (lane L2), `spec/tla/RESULTS_R9.md`, README row.
-   **Result:** 8 lanes PASS exhaustively (MaxTerm 1-2, restart, fence, outside-S operator promotion); 1 lane NOT
    COMPLETED. 15 of 17 guard removals give counterexamples; "does not degrade" and the "positioned" part of the
    lease condition are redundant at these bounds. R9's text needs four changes (RESULTS_R9.md section 5): every
    member of A acks only applied entries (the leased-only wording is refuted); a lease only to a caught-up member;
    the degrade clause is implied by the A rule; R9 relies on R4's holder rule under outside-S promotion.
-   **QA:** two independent adversarial passes; findings applied (RESULTS_R9.md section 6).
-   **Not changed:** `docs/SNC_GUARANTEES.md`, `docs/AFR_001_SAFETY_ANALYSIS.md` (owned by the AFR thread). R9 is
    not frozen.
-   **Next action:** STOP for cody's and Codex's review.

### 2026-11-17 UTC --- Claude (Claude Code): SNC-AFR-001 reconciliation blockers, bounded model check (models and docs only)

-   **Trigger:** Codex's review of PR #153 (`docs/handoff/PR153_Codex_Review.md`): merge #153 (done), then one
    preregistered step with exactly three cases, the acknowledged-LSN standby read rule in the proposed text, and
    three-way review.
-   **Output:** `spec/tla/ReconBlockers.tla` and `.cfg`; `docs/AFR_001_RECON_BLOCKERS.md` (preregistration committed
    as ccb88f7 before any counted run, results, review, limits); R9-F in `docs/AFR_001_SAFETY_ANALYSIS.md` and G-30
    clause F; on-site text fixes to R6.3′, 2.2 (completion end marker), 2.4 (open D-06 items) and G-15.
-   **Result:** C1 (binding), C2 (four-node cross-term block) and C3 (two entries, crash, self re-promotion) PASS
    exhaustively; MB, MI and MNH give the predicted counterexamples; the three reachability probes are reached. 10 of
    10 launches, no reruns, no fallbacks. Bounds are narrow (section 5). R9-F is text only and outside the freeze set.
-   **QA:** three adversarial reviewers, no blocker; 20 findings, text fixes applied, the rest disclosed or UNRESOLVED.
-   **Not authorized and not done:** C++/Rust, R640, D-02 acceptance, any freeze, m = 2 change.
-   **Next action:** STOP for Codex's and cody's review.

### 2026-11-17 UTC --- Claude (Claude Code): SNC-AFR-001 protocol-acceptance review of R2′ and R9 (docs only)

-   **Trigger:** Codex's review of #154 (`docs/handoff/PR154_Codex_Review.md`, filed): merge #154 (done), then one
    focused review that consolidates the evidence from #151-154, says which guarantees are checked and which are
    argued, and records the remaining obligations. No new runs.
-   **Output:** `docs/AFR_001_PROTOCOL_ACCEPTANCE_R2P_R9.md`. Two corrections to `docs/AFR_001_RECON_BLOCKERS.md`:
    MI shows only the whole pending-intent block necessary; a node with a pending intent can be in S.
-   **Result:** R2′ supported for advancing toward a conditional freeze, excluding 4.2 and P5's silent-loss clause
    (D-02) and conditioning R6.3′ items 2-3 on one metadata store per node; R9-A..E candidate set once `ack_p` is
    defined in R9-B; R9-F text only. Obligations O1-O8.
-   **QA:** three adversarial reviewers (CHECKED claims, ARGUED rows and omissions, downstream); 2 blockers and about
    20 findings, all applied.
-   **Not authorized and not done:** any freeze, C++/Rust, R640, D-02 acceptance, m = 2 change.
-   **Next action:** STOP for Codex's and cody's review.

### 2026-11-17 UTC --- Claude (Claude Code): owner decision recorded: conditional freeze of R2′ and R9-A to R9-E (docs only)

-   **Trigger:** cody's "Yes." (2026-11-17 23:16 UTC) to Codex's five recommendations on #155, put to cody as one
    decision. #155 merged (0fa7a46); Codex's review filed as `docs/handoff/PR155_Codex_Review.md`.
-   **Output:** `docs/handoff/PR155_Owner_Decision.md` (the decision, the exact frozen text, exclusions, conditions);
    `ack_p` defined in R9-B; freeze markers in `docs/AFR_001_SAFETY_ANALYSIS.md`, `docs/AFR_001_R2_AND_SINGLE_COPY.md`,
    `docs/AFR_001_PROMOTION_DURING_RECON.md` and `docs/SNC_GUARANTEES.md` (G-15, G-30, D-03, D-06).
-   **Frozen (contract only):** R2′ (rules 1-5, P1-P7 with P6′, S1-S5 with S2′, R6.3′ items 1-3, completion
    requirements, 4.2's new-term rule) and R9-A to R9-E. **Excluded:** P5's and 4.2's silent-loss guarantees, TEXT ONLY
    clauses, R9-F, D-02. **Condition:** one logical atomic metadata authority per node.
-   **Not authorized:** C++ or Rust, R640, X-2, D-02 acceptance, R9-F freeze, m = 2 change.
-   **Next action:** the D-06 storage-format and metadata-atomicity design, as a separate docs-only PR.


### 2026-11-17 UTC --- Claude (Claude Code): AFR-D-06 storage format and node metadata atomicity design (docs only, PROPOSED)

-   **Trigger:** owner decision of 2026-11-17 (`docs/handoff/PR155_Owner_Decision.md`), "Next, authorized"; #156 merged
    (38ad581).
-   **Output:** `docs/AFR_001_D06_STORAGE_METADATA.md`. Prior art from primary sources (Raft, KIP-101, Kafka
    checkpoints, LMDB, PostgreSQL, CockroachDB, TiKV raft-engine). Recommendation: one node-wide A/B metadata record
    (today's superblock, 8 KiB) holding term, per-stream intent and reseed state; per-record WAL terms; void rule
    instead of a valid-end marker; completion steps with a state rebuild; no per-shard split.
-   **Owner question:** a recorded revision of the frozen `H_i` paragraph (term history derived from per-record terms
    with a floor in the oldest retained segment's header; damage to it is WAL damage, D-02).
-   **Review:** three adversarial rounds (3 + 1 + 1 reviewers), 8 blockers found and fixed or put to the owner; round 3's
    fixes not re-reviewed. A small model of completion is proposed, not run.
-   **Not authorized:** C++ or Rust, R640, X-2, D-02 acceptance, R9-F freeze, m = 2 change.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): term-history owner decision recorded; completion crash model run (docs/model only)

-   **Trigger:** Codex's reviews of #157 and #156 (filed in `docs/handoff/`); cody's "Yes." (2026-11-18 00:00 UTC) to
    deriving the term history from WAL records under Codex's four conditions.
-   **Output:**
    -   `docs/handoff/PR157_Owner_Decision.md`;
    -   a recorded revision of the `H_i` paragraph, conditionally approved and with the conditions quoted verbatim, in
        `docs/AFR_001_SAFETY_ANALYSIS.md`, mirrored in G-14, D-02, R-23 and D-06 4.2;
    -   metadata rollback recorded as an explicit D-02/R-23 blocker;
    -   `spec/tla/Completion.tla` and `docs/AFR_001_COMPLETION_CRASH.md`: preregistered (554ec32; revision 2 18d1891).
-   **Results:** every lane matched its preregistered expectation. Design lanes PASS, up to 123.9M states. All 7
    mutations FAIL; the probes reached their states. Two independent reviewers found 4 MAJOR issues, all fixed.
    Revision 2 was not reviewed again.
-   **Not accepted:** D-06, the completion procedure, D-02.
-   **Not authorized:** C++ or Rust, R640, migration design.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): D-06 checkpoint/reclaim boundary, revision 2 model review, format reconciliation (docs only)

-   **Trigger:** Codex's review of #158 (`docs/handoff/PR158_Codex_Review.md`): merge #158, hold D-06 acceptance,
    first a focused review of the revised model and of the checkpoint/reclaim boundary, then reconcile the storage
    format decisions. #158 merged (67b81f2).
-   **Output:** `docs/AFR_001_D06_BOUNDARY.md`:
    -   the floor's single authority is the manifest (`retain_from`, `floor_term`, `start_term`); segment headers are a
        checked link (FL); rules for reclaim, recovery, seed and truncation; a crash table; prior art from primary
        sources (PostgreSQL, RocksDB, etcd, Kafka as the contrast, Raft);
    -   an independent break-it review of `Completion.tla` revision 2: 2 MAJOR (reopen kept a zero header; catch-up
        reads during completion), fixed in the D-06 text; the model's conclusion narrowed to "while serving";
    -   an independent break-it review of the boundary: 1 BLOCKER (`max_lsn` too low; redefined), 2 MAJOR (orphan
        streams, chain check against void records), all fixed;
    -   21 storage-format items, each DECIDED, PROPOSED or UNRESOLVED.
-   **Proposed, not run:** a bounded revision 3 of the completion model (section 4).
-   **Not accepted:** D-06, D-02. **Not authorized:** C++ or Rust, R640, migration design.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): completion model revision 3 run; D-06 items 4-14 decision package (docs/model only)

-   **Trigger:** Codex's review of #159 (`docs/handoff/PR159_Codex_Review.md`): merge #159 (a739f31), run the bounded
    revision 3 verification, keep floor/reclaim as an explicit obligation, then review items 4-14 as one decision.
-   **Output:** `spec/tla/Completion.tla` revision 3, preregistered in 988faa8 before any counted run
    (`docs/AFR_001_COMPLETION_CRASH.md` sections 7-8); `docs/AFR_001_D06_FORMAT_DECISION.md`.
-   **Results:** every lane matched its preregistered expectation. Design lanes PASS: D1 4.9M, D2 (MaxCrash 3) 31.5M,
    T3 (MaxTrunc 3) 210.7M states in 1 h 50 min. All 9 mutations FAIL; 4 probes reached. One independent reviewer
    found no model defect; 2 MAJOR and 8 MINOR wording/scope findings, fixed or disclosed.
-   **Obligation O-FLOOR:** floor/reclaim crash consistency is argued, not model-checked.
-   **Recommendation (for the owner):** conditionally accept items 4-14 as D-06's storage format; final acceptance
    waits on D-02; R-23 blocker; O-FLOOR open.
-   **Not accepted:** D-06, D-02. **Not authorized:** C++ or Rust, R640, migration design.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): D-06 conditional acceptance recorded; storage-system comparison for D-02, R-23, O-FLOOR (docs only)

-   **Trigger:** Codex's review of #160 (`docs/handoff/PR160_Codex_Review.md`): merge #160 (b24fe20), then a focused
    source-level comparison of RocksDB, etcd, CockroachDB, TiKV, PostgreSQL, LMDB, Kafka and Raft.
-   **Owner decision recorded:** D-06 items 4-14 CONDITIONALLY ACCEPTED under Codex's six conditions
    (`docs/handoff/PR160_Owner_Decision.md`).
-   **Output:** `docs/AFR_001_STORAGE_COMPARISON.md` (mechanism and failure-coverage matrices, candidates K1-K8,
    compatibility, costs, a promising D-02 direction, U1-U13); evidence notes in `docs/prior_art/`.
-   **Finding:** none of the systems researched detects a lost newest acknowledged flush, or a metadata rollback, from
    local evidence. Under frozen R2′ peers cannot repair a loss on the promoted member for any `|S|`.
-   **Direction (promising, not accepted):** (c) frames plus a pre-ack watermark, with a truncation rule still to be
    designed. For R-23, a mirrored A-then-B write was broken in review (lost write plus crash); R-23 stays a blocker.
-   **Review:** three independent reviewers (source fidelity, architecture, adversarial); 1 BLOCKER and 15 MAJOR
    findings fixed in the text or recorded as UNRESOLVED (U3, U11, U12).
-   **Not accepted:** D-02, R-23, O-FLOOR. **Not authorized:** X-2, R640, C++ or Rust, migration.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): crash-consistent design for U3, U10, U11, U12 (docs only)

-   **Trigger:** Codex's review of #161 (`docs/handoff/PR161_Codex_Review.md`, transcribed from screenshots; only the
    end was provided): merge #161 (74a297a), keep D-02 on HOLD with (c) leading, design U3/U10/U11/U12, keep the
    peer-argument distinction.
-   **Output:** `docs/AFR_001_D02_CRASH_DESIGN.md`: four-slot mirrored node record with a duplicate-before-advance
    rule (U3); whole-segment creation, reopen by rename, void bytes not judged (U10); watermark drained and lowered
    inside the intent window, with the `L + 1` nonce (U11); watermark versus floor rules (U12). Section 7 lists
    every proposed revision; none accepted.
-   **Review:** three independent reviewers; 1 BLOCKER and 8 MAJOR fixed; fixes not re-reviewed; V1-V7 open.
-   **Not accepted:** D-02, R-23, O-FLOOR. **Not authorized:** X-2, models, R640, C++ or Rust, migration.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): V4, four-slot re-review, watermark/atomicity analysis (docs only)

-   **Trigger:** Codex's review of #162 (`docs/handoff/PR162_Codex_Review.md`): merge #162 (7b05c71), verify V4,
    re-review the four-slot rules, analyse the watermark against the node-wide atomicity condition.
-   **Output:** `docs/AFR_001_D02_FOLLOWUP.md`; fixes to `docs/AFR_001_D02_CRASH_DESIGN.md` sections 2 and 3(e).
-   **Results:**
    -   V4 answered: no truncation below the answering primary's divergence point, but yes by design after a term
        change (unacknowledged entries only), and an identical entry can return. 3(e)'s FL-chain claim was too strong;
        its safety now rests on the watermark and G-15 [INF].
    -   Re-review: 1 BLOCKER (slot adjacency) and 1 MAJOR (init crash) fixed; V8 (process-kill in-flight I/O) open.
    -   Atomicity: a proposed four-part test; the ruling is cody's.
-   **Proposed, NOT started:** one small preregistered model (`MetaWatermark.tla`, section 4), Codex's item 4. It
    needs cody's explicit yes.
-   **Not accepted:** D-02, R-23, O-FLOOR, D-06 revisions. **Not authorized:** the model, X-2, R640, C++ or Rust.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): MetaWatermark crash model (spec/tla, docs)

-   **Trigger:** cody's yes (18:00 UTC) to the one small preregistered model of `docs/AFR_001_D02_FOLLOWUP.md`
    section 4 (Codex's item 4 on #162).
-   **Output:** `spec/tla/MetaWatermark.tla`, `.cfg`; `docs/AFR_001_D02_MODEL.md` (preregistration 3aa39d6,
    revision 2 preregistration 8104678, results, two independent reviews).
-   **Results (bounded; MaxGen 6, MaxCrash 3, one fault, MaxLsn 4, L 1 and 2):**
    -   U3 four-slot record with rule 4 and spacing: PASS; NoRule4, BootFirst, Adjacent, K5, A/B all roll back.
    -   U10-U12, serial data writes: PASS; removing the drain, the lowering-before-clear, the nonce check (L 1) or
        ack-after-watermark each breaks a property.
    -   Revision 1 K5 lane was vacuous (model defect), fixed in revision 2.
    -   Design gaps for cody and Codex: two data writes in flight make a crash alone refuse (recommend stating one
        flush in flight per stream, as the code does); a lost `L + 1` binding revives voided entries above `W` once
        one append moves the watermark, and 3(e) is self-contradictory on whether that is harmful (recommend the
        strict ruling, carrying `(L + 1, nonce)` in every watermark write; not checked).
-   **Not accepted:** D-02, R-23, O-FLOOR, D-06 revisions. **Not authorized:** revision 3, X-2, R640, C++ or Rust.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): owner decisions OD-1..OD-4; MetaWatermark revision 3 (spec/tla, docs)

-   **Trigger:** Codex's updated review of #163 (`docs/handoff/PR163_Codex_Review.md`); #163 merged (377598f); cody's
    yeses recorded in `docs/handoff/PR163_Owner_Decisions.md` (OD-1 one data flush in flight per stream; OD-2
    persistent `(L + 1, nonce)` binding; OD-3 revision 3; OD-4 watermark as a validator only, conditionally).
-   **Output:** design 3(e), 4, 5 updated; `MetaWatermark.tla` revision 3 (prereg 37c8b14), results and review in
    `docs/AFR_001_D02_MODEL.md` sections 12-14.
-   **Results:** all 85 runs as preregistered; the persistent binding closes the revision-2 counterexample (W0 PASS,
    BindOnce FAIL at layout B, L 1). Review: no BLOCKER; MAJOR open for the owner: a lost unlink revives the same
    void entries (recommend refusing segments above `L` with a nonce older than the binding; not modelled).
-   **Not accepted:** D-02, R-23, O-FLOOR. **Not authorized:** revision 4, X-2, R640, C++ or Rust.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): obsolete-segment rule specified (docs only)

-   **Trigger:** Codex's review of #164 (`docs/handoff/PR164_Codex_Review.md`); #164 merged (f48aa34). Codex items 3-4:
    specify the obsolete-segment rule precisely and check it.
-   **Output:** `docs/AFR_001_D02_OBSOLETE_SEGMENT.md`; design 3(b), 3(e) updated.
-   **Results:** first rule (order by record generation) broken in review (1 BLOCKER, 3 MAJOR) and dropped. Second
    rule R-CHAIN: each segment header carries `prev_nonce` next to `prev_term`, checked against the directory; no
    ordering, no new authority. Re-review: no BLOCKER; one carried MAJOR (spare header torn from its first frame, U2,
    pre-existing for `prev_term`; fix proposed). Written check [INF] only.
-   **Proposed, NOT started:** revision 4 of `MetaWatermark.tla` (section 7). Needs cody's yes.
-   **Not accepted:** R-CHAIN, D-02, R-23, O-FLOOR. **Not authorized:** revision 4, X-2, R640, C++ or Rust.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): owner decisions OD-5, OD-6; MetaWatermark revision 4 (spec/tla, docs)

-   **Trigger:** Codex's review of #165 (`docs/handoff/PR165_Codex_Review.md`); #165 merged (e61f1ba). cody: "Yes, on
    both." recorded in `docs/handoff/PR165_Owner_Decisions.md` (OD-5 lost-unlink revival is harmful, recovery refuses;
    OD-6 R-CHAIN is the direction to verify, not frozen). Revision 4 started under the standing rule for pasted reviews.
-   **Output:** `MetaWatermark.tla` revision 4 (prereg 47f8ce4: `pn`, R-CHAIN check, NoChain, NoVoidRevival); results
    and review in `docs/AFR_001_D02_MODEL.md` sections 15-17.
-   **Results:** all 113 runs as preregistered; NoChain fails NoVoidRevival at A/L1 only. Review: no BLOCKER; MAJOR:
    only one link is exercised, and three wrong variants of the rule survive, so the claim is narrowed to that trace.
-   **UNRESOLVED:** U2 spare header, O-R reseed, C15 same-nonce (Codex: before final acceptance); rollover, spare and
    `E + 1` links; `S` other than segment 1; two-fault cases. A revision 5 is proposed, NOT authorized.
-   **Not accepted:** R-CHAIN (OD-6), D-02, R-23, O-FLOOR. **Not authorized:** revision 5, X-2, R640, C++ or Rust.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): MetaWatermark revision 5, SegChain.tla (spec/tla, docs)

-   **Trigger:** Codex's review of #166 (`docs/handoff/PR166_Codex_Review.md`; only its later part was pasted), "YES to
    Revision 5"; cody: "Yeah, 166 is approved to be merged" (#166 merged, 2bc73a0).
-   **Output:** `spec/tla/SegChain.tla` (prereg 556e568) with four narrow lane sets; results and review in
    `docs/AFR_001_D02_MODEL.md` sections 18-20.
-   **Results:** 123 runs, 120 as preregistered, 3 deviations traced. U2: today's order refuses after a crash alone;
    both fixes pass, only header-before-rename passes without a new scan rule (recommended). C15 same-nonce
    replacement passes. Wrong links (constant, zero, n-1, fixed at prepare) now fail. Review: no BLOCKER; MAJOR 1
    "check only the newest" fails under a lost directory block, so R-CHAIN stays on every segment; MAJOR 2 the
    seed's binding is needed only if a seed may rename over an old name.
-   **UNRESOLVED:** O-R (does R6.5 meet C-S and replace the binding), crashes inside seed/completion/recovery,
    `L = retain_from - 1`, V8 late writes vs C15, header sector atomicity, FL-floor, O-FLOOR, bounds.
-   **Not accepted:** R-CHAIN (OD-6), D-02, R-23, O-FLOOR. **Not started:** the consolidated D-02 acceptance review.
    **Not authorized:** X-2, R640, C++ or Rust.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): consolidated D-02 architectural acceptance review (docs)

-   **Trigger:** Codex's review of #167 (`docs/handoff/PR167_Codex_Review.md`, filed verbatim): #167 approved and
    merged (9cc7514); section 3 asks for a consolidated D-02 acceptance review, docs and analysis only, then STOP.
-   **Output:** `docs/AFR_001_D02_ACCEPTANCE_REVIEW.md` (Codex's 10 items); stale lines fixed on site in
    `docs/AFR_001_D02_CRASH_DESIGN.md` (3(e), V8) and `docs/AFR_001_D02_OBSOLETE_SEGMENT.md` (status, section 7).
-   **Results:** D-02 not ready. V8 answered from Linux v6.12 source: async `O_DIRECT` io_uring writes outlive a dead
    process, io-wq and AIO are drained, today's directory lock does not cover it. Review BLOCKER: 3(b) reopens the
    newest segment as is after a kill. O-R: no per-stream reseed procedure exists (RS-0..RS-6 proposed). Rule 4 vs
    R9-A/R9-B is a choice for the owner. Ten blockers, B1-B10.
-   **Review:** two independent Opus break-it reviews (storage mechanics; contracts and D-06): 1 BLOCKER, 12 MAJOR,
    all taken up; fixes not re-reviewed.
-   **Recommendation:** one text-only design note (V8 rules, TMP naming, RS-0..RS-6, rule 4 re-review, missing
    design-7 rows), three-way review, no model; then an owner-decision package (Y1-Y6).
-   **Not accepted / not authorized:** D-02 (HOLD), R-23, O-FLOOR, Y1-Y6 (Codex recommendations or proposals only),
    any model revision, X-2, R640, C++, Rust, migration.
-   **Next action:** STOP for Codex and cody.

### 2026-11-18 UTC --- Claude (Claude Code): D-02 restart safety, spare/TMP, per-stream reseed, ack semantics (docs)

-   **Trigger:** Codex's review of #168 (`docs/handoff/PR168_Codex_Review.md`, filed verbatim): #168 merged
    (107b157); next task = one focused design note, sections A-E, three-way adversarial review, then STOP.
-   **Owner decisions:** cody 23:09 UTC "Yes, I'm going with your recommendations." => OD-7 (R-CHAIN every retained
    segment), OD-8 (HeaderFirst + RENAME_NOREPLACE + spare.tmp namespace), OD-9 (same-nonce replacement), design
    directions only (`docs/handoff/PR168_Owner_Decisions.md`). Y4, Y5, Y6 HOLD.
-   **Output:** `docs/AFR_001_D02_RESTART_RESEED_NOTE.md`: A V8 rules (V8-1 replace newest segment after restart,
    V8-L lock on the I/O descriptor, recommended over V8-A); B name spaces, HeaderFirst recovery, EEXIST rule; C
    per-stream reseed RS-0..RS-6 (one reseed per node, memory rebuilt from the part, published by one ordinary
    checkpoint); D no frozen text requires watermark coverage, R9-A′ proposed, recovery raises W; E D-06 inventory
    E1-E25 with conflicts; F coordinator's checks (two-phase recovery, v6.8 kernel, OD-9 reason = binding, watermark
    limits, I/O errors, pinned premises). On-site fixes in CRASH_DESIGN 6 and ACCEPTANCE_REVIEW 8.
-   **Review:** three Opus break-it reviews: 2 BLOCKER (reseed memory state; concurrent reseeds), ~10 MAJOR, all taken
    up; fixes and section F not re-reviewed.
-   **Not accepted / not authorized:** D-02, R-23, O-FLOOR, Y4-Y6, R9-A′, any model, X-2, R640, C++, Rust, migration.
-   **Next action:** STOP for Codex and cody.

### 2026-11-19 UTC --- Claude (Claude Code): SNC durability contract, consolidated (docs)

-   **Trigger:** Codex's review of #169 (`docs/handoff/PR169_Codex_Review.md`; #169 merged 849f7b9) and Codex's review
    of the coordinator's 16-finding assessment (`docs/handoff/Assessment_Codex_Review_2026-11-19.md`; the assessment
    is filed as `docs/handoff/Coordinator_Adversarial_Assessment_2026-11-18.md`): one consolidation package, folding
    in #169's required next work, three-way adversarial review, then STOP.
-   **Output:** `docs/AFR_001_DURABILITY_CONTRACT.md`: fault model FM-1..FM-16 and what the watermark does not detect;
    one twelve-step recovery state machine (phase 1 read only, PENDING floor case resolved, segments under V8-L,
    ENOSPC, hung device, G-48 terms, supported platform); refusal-to-repair matrix; the 16 findings against #169;
    precise R9-A′ text and every frozen text whose meaning moves; whole-node in-place reseed recommended (not
    selected), amended reseed steps, R6.5 revision proposed; D-06 E26-E29, E14′; prior art (FAST 2018 CTRL, etcd
    v3.5.17 WAL chain: supplements, replaces nothing) and witness facts; obligations M-1, E-1..E-3 as proposals;
    closing order; decisions Y5, Y6a, Y6b, Y6c-1, Y6c-2, Y7, Y4 HOLD. On-site fixes in the restart/reseed note.
-   **Review:** round 1 re-review of the note's C, F, D/7 and the draft (10 MAJOR); round 2 on the integrated
    contract (23 MAJOR, no BLOCKER); all taken up; round-2 fixes not re-reviewed.
-   **Not accepted / not authorized:** D-02, R-23, O-FLOOR, Y4-Y7, any model, experiment, X-2, R640, C++, Rust,
    migration, freeze.
-   **Next action:** STOP for Codex and cody.

### 2026-11-19 UTC --- Claude (Claude Code): durability re-review and owner-decision package (docs)

-   **Trigger:** Codex's review of #170 (`docs/handoff/PR170_Codex_Review.md`; #170 merged 1558aa6), section 4:
    focused three-way re-review of the corrected contract, the G-48 initial-seed question, a concise owner-decision
    package, then STOP.
-   **Output:** `docs/AFR_001_DURABILITY_DECISIONS.md` (decisions Y5, Y6a, Y6b, Y6c-1, Y6c-2, new Y8; Y7 and Y4
    HOLD; effects on frozen texts; evidence; E-1..E-3 data-safety check; argument-only invariants; blockers B1-B8;
    round 3 record). The seed crash refusal is an **unresolved violation** of G-48, not an exception; a second
    crash-only refusal found (links generation after the first record write); seed marker (E30) and creation order
    (E31) proposed. Contract fixed on site: step 9 syncs before the raise, orphan rule, FM-10 conditional, R6.5
    revision text and I2-I5 gap, section 3 kind C, section 9 safeguards. Superseded markers in the note, boundary
    rule 5, crash design 0 and REPLICATION.md.
-   **Review:** round 3, 12 MAJOR, no BLOCKER, all fixed; the fixes are not re-reviewed.
-   **Not accepted / not authorized:** D-02, R-23, O-FLOOR, Y4-Y8, R9-A′, the R6.5 revision, any model, experiment,
    X-2, R640, C++, Rust, migration, freeze.
-   **Next action:** STOP for Codex and the owner.

### 2026-11-19 UTC --- Claude (Claude Code): owner decisions on #171; targeted final review; I2-I5 for R6.5 (docs)

-   **Trigger:** Codex's review of #171 (`docs/handoff/PR171_Codex_Review.md`; #171 merged 32c040f) and the owner's
    decision to follow it exactly.
-   **Recorded:** `docs/handoff/PR171_Owner_Decisions.md`: OD-10 (Y5, R9-A′, recorded revision, written in place in
    SA R9 and G-30 with the earlier text kept), OD-11 (Y6a), OD-12 (Y6b), OD-14 (Y8) design directions, OD-13
    (Y6c-1) initial direction; Y6c-2 CONDITIONAL, not accepted; Y4, Y7 HOLD.
-   **Output:** `docs/AFR_001_R65_INVARIANTS.md` (I2-I5 for the complete-but-unpositioned state U; rules U1-U4;
    premise P on D-02; Y9 as defence in depth); round 4 of the review in `docs/AFR_001_DURABILITY_DECISIONS.md`
    section 7 (17 MAJOR, no BLOCKER, eight counterexamples recorded, all fixed on site, not re-reviewed); exact
    experiment safeguards in contract section 9.
-   **Not accepted / not authorized:** Y6c-2, Y9, Y4, Y7, D-02, R-23, O-FLOOR, any model, experiment (E-1, E-1b, E-2,
    E-3, M-1), X-2, R640, C++, Rust, migration, freeze. Codex's priorities 2-5 not started.
-   **Next action:** STOP for Codex and the owner.

### 2026-11-19 UTC --- Claude (Claude Code): Y9 report identity, premise P evidence, round-5 review (docs)

-   **Trigger:** Codex's review of #172 (`docs/handoff/PR172_Codex_Review.md`; #172 merged 87513ca).
-   **Output:** `docs/AFR_001_REPORT_IDENTITY.md` (positioning alone fails under delayed reports and, under `m = 2`,
    breaks I4 through a Grow; Y9-T recommended: a report names its entry `(term, lsn)` and counts only if the
    primary's log holds it); `docs/AFR_001_DURABILITY_DECISIONS.md` section 8 (premise P = P-1..P-4; P-2 does not hold
    in today's code) and section 9 (round 5: 2 BLOCKER, 11 MAJOR, fixed on site, not re-reviewed: seed copies WAL
    through `max_lsn`, orphan rule, E32 incarnation, budget counting of FM-12, tmpfs for E-1, RS-0 grant wait).
-   **Not accepted / not authorized:** Y9, Y6c-2, Y4, Y7, D-02, R-23, O-FLOOR, any model, experiment, X-2, R640,
    C++, Rust, migration, freeze.
-   **Next action:** STOP for Codex and the owner.

### 2026-11-19 UTC --- Claude (Claude Code): round-6 targeted review, Y9-T revised, P-2/P-3 code changes (docs)

-   **Trigger:** Codex's review of #173 (`docs/handoff/PR173_Codex_Review.md`; #173 merged a975517).
-   **Output:** `docs/AFR_001_DURABILITY_DECISIONS.md` section 10 (round 6: 4 BLOCKER, 6 MAJOR, fixed on site, not
    re-reviewed): reports also carry the reporter's incarnation (a pre-reseed report otherwise counts after a Grow);
    RS-0's wait precedes RS-1 and runs from the later of last grant and boot; new recovery step 9a (no record before
    the remap checkpoint's record write; today's order is a nonconformance); the buffered WAL is outside every
    guarantee; P-2 also fails on standbys (`last_lsn = 0` on replicated installs); `E` defined for idle streams;
    E30 states the copied segment; RS-6 `max_lsn`. Section 10.1 lists the code changes P-2, P-3 and E30 need (not
    written). `docs/AFR_001_REPORT_IDENTITY.md` section 4.
-   **Not accepted / not authorized:** Y9, Y6c-2, Y4, Y7, D-02, R-23, O-FLOOR, any model, experiment, X-2, R640,
    C++, Rust, migration, freeze.
-   **Next action:** STOP for Codex and the owner.

### 2026-11-19 UTC --- Claude (Claude Code): round-7 re-review, buffered-WAL questions, convergence table (docs)

-   **Trigger:** Codex's review of #174 (`docs/handoff/PR174_Codex_Review.md`; #174 merged e6a3e0b).
-   **Output:** `docs/AFR_001_DURABILITY_DECISIONS.md` section 11 (round 7: 2 BLOCKER, 6 MAJOR, fixed on site, not
    re-reviewed): step 9a and RS-6 checkpoints set `start_lsn = E + 1` explicitly; added streams get segment 1 first;
    step 9a mutates and reclaims nothing; `E` from the H pass; reports also carry the reporter's term; incarnation =
    (node nonce, generation); the kernel `-ENOTBLK` fallback named as a residual premise; a concrete start gate for
    the buffered WAL. 11.1 answers Codex's five buffered-WAL questions; 11.2 tabulates findings per round (rounds 6-7:
    most findings sit in the previous round's fix text); 11.3 recommends a bounded model of the report/reseed
    protocol before any yes on Y9 (needs the owner's go).
-   **Not accepted / not authorized:** Y9, Y6c-2, E32, the buffered-WAL exclusion, Y4, Y7, D-02, R-23, O-FLOOR, any
    model, experiment, X-2, R640, C++, Rust, migration, freeze. G-48 not closed.
-   **Next action:** STOP for Codex and the owner.

### 2026-11-19 UTC --- Claude (Claude Code): preregistered report/reseed model plan, RWF_DSYNC analysis (docs)

-   **Trigger:** Codex's review of #175 (`docs/handoff/PR175_Codex_Review.md`; #175 merged 20cc2a5).
-   **Output:** `docs/AFR_001_REPORT_MODEL_PREREG.md`: a plan only (no model written, nothing run) for
    `spec/tla/ReportReseed.tla` on top of `ReconBlockers.tla`: reports as messages, counting by entry, incarnation
    and term, untimed grants with the RS-0 wait, reseed with partial copy, wipe, R7 outside S; `AckSound`,
    `GrowSound`, `AckedPreserved`; seven mutations; lanes A (3 nodes) and B (4 nodes); 17 launches, 2 h caps,
    fallbacks fixed in advance. One review (6 BLOCKER, 7 MAJOR) taken up. Text gaps W-1 and W-2 found.
    `docs/AFR_001_DURABILITY_DECISIONS.md` section 12: Linux v6.8 sources show a successful `RWF_DSYNC` write is
    durable on either path, but a failed fallback write leaves clean cached pages a restart reads; proposed Y10:
    `O_DIRECT` recovery and catch-up reads. Section 13: owner questions.
-   **Not accepted / not authorized:** the model campaign itself, Y9, Y10, W-1, W-2, Y6c-2, E32, Y4, Y7, D-02, R-23,
    O-FLOOR, any experiment, X-2, R640, C++, Rust, wire format, migration, freeze.
-   **Next action:** STOP for Codex and the owner.

### 2026-11-19 UTC --- Claude (Claude Code): model preregistration corrections A-C, Y10 verification list (docs)

-   **Trigger:** Codex's review of #176 (`docs/handoff/PR176_Codex_Review.md`; #176 merged 4c7035a).
-   **Output:** `docs/AFR_001_REPORT_MODEL_PREREG.md` sections 9-10 and in place: Ack faithful to the text (authority
    from every member of A, `p`'s own view of S with `|S| ≥ 2`, a missed shrink as a lost reply; no permissive lane);
    reports as immutable records naming the sender; coverage reset with its positioning record; message bounds
    checked against every expected trace; assumption register AS-1..AS-10 (W-1, W-2 proposed); three-way fidelity
    check of the `.tla` before sizing. `docs/AFR_001_DURABILITY_DECISIONS.md` section 14: Y10's six checks against
    Ubuntu 6.8.0-149 source (package diff applied to v6.8): success path durable on both paths; failed fallback
    writes leave clean cached pages; `O_DIRECT` reads go to the device on the supported configuration; a direct
    read writes back dirty pages (phase-1 choice UNRESOLVED); `adopt_spare` is a third read path.
-   **Not accepted / not authorized:** the model campaign (no owner go yet; nothing written or run), Y9, Y10, W-1,
    W-2, Y6c-2, E32, Y4, Y7, D-02, R-23, O-FLOOR, experiments, X-2, R640, C++, Rust, wire format, migration, freeze.
    The buffered-WAL exclusion stays.
-   **Next action:** STOP for Codex and the owner.

### 2026-11-19 UTC --- Claude (Claude Code): ReportReseed model stopped at the fidelity check (model, docs)

-   **Trigger:** the owner's GO for the campaign (2026-11-19 16:06 UTC) and Codex's review of #177
    (`docs/handoff/PR177_Codex_Review.md`; #177 merged b2dbede).
-   **Output:** `spec/tla/ReportReseed.tla`, `report_reseed_cfg.sh`; `docs/AFR_001_REPORT_MODEL_PREREG.md` sections
    11-12. Writing the model found F-1 (Grow during a reseed). The three-way fidelity check broke the correct
    protocol with every rule on: F-2 (R7 outside S, a truncation inside a live grant) and F-3 (a wipe seeded from a
    deposed primary), both TLC-confirmed and replayable (`ReportReseedTrR7`, `ReportReseedTrW`), plus H-1 (a delayed
    R6.2 request, not expressible in the model). By the stop rule this blocks Y9-T as written. No counted run was made.
-   **Recommendation (needs the owner's yes, architectural):** P1 grants name the granter's incarnation and counts
    need a matching live grant; P2 nothing is discarded under a live grant; P3 RS-1 is preceded by a version-bumping
    compare-and-set on R. Then a re-preregistered model.
-   **Not accepted / not authorized:** Y9, Y10, W-1, W-2, W-3, P1-P3, Y6c-2, E32, Y4, Y7; D-02, R-23, O-FLOOR open; no
    X-2, R640, C++, Rust, wire format, migration, freeze. The buffered-WAL exclusion stays.
-   **Next action:** STOP for Codex and the owner.

### 2026-11-19 UTC --- Claude (Claude Code): live-grant revision package P1-P3 (docs)

-   **Trigger:** Codex's review of #178 (`docs/handoff/PR178_Codex_Review.md`; #178 merged 3f07bc4).
-   **Output:** `docs/AFR_001_LIVE_GRANT_PROPOSAL.md`: rules LG-1..LG-6 and an R1.1 change (count a member only
    under a live grant naming its incarnation; a new incarnation at every boot and marker write; no destructive action
    until `W` after the last grant and the process start; a version-only CAS on R before a reseed, wipe or empty-disk
    boot; append continuity), messages and state transitions, a safety argument, cases F-1, F-2, F-3, H-1 and C1-C11,
    answers to Codex's section 3 (F-2 is an additional G-11 violation, not inside G-35), changes to frozen and
    accepted texts, redundancies (W-1, W-2, W-3, the reporter-term check), costs (at most one `W` per destructive
    action), prior art (KIP-903, KIP-966, VR Revisited 4.3), and a model plan with mandatory regression traces and
    mutations N1-N16. Two independent reviewers: 2 BLOCKER and about 15 MAJOR, all fixed in text, not re-reviewed.
    New pre-existing gap L-1: R7 case 1 after a missed shrink lets two primaries hold authority; open, outside this
    package.
-   **Not accepted / not authorized:** LG-1..LG-6, the R1.1 change, Y9 (BLOCKED), Y10, W-1, W-2, W-3, Y6c-2, E32, Y4,
    Y7; D-02, R-23, O-FLOOR open; no model, no run, no X-2, R640, C++, Rust, wire format, migration, freeze.
-   **Next action:** STOP for Codex and the owner.

### 2026-11-19 UTC --- Claude (Claude Code): L-1 analysis and LiveGrant model package (model, docs)

-   **Trigger:** Codex's review of #179, section 8 (`docs/handoff/PR179_Codex_Review.md`), and the owner's decision
    OD-15 (`docs/handoff/PR179_Owner_Decisions.md`: LG-1..LG-6 and R1.1 are design directions only).
-   **Output, part A:** `docs/AFR_001_L1_AUTHORITY.md`, `spec/tla/L1Authority.tla` and `.cfg`. L-1 is real: a
    degrading shrink chosen with its reply lost, then R7 case 1 outside S, gives two authority holders (9-step TLC
    trace). Proposed R8.0 (A-1): every R change names its base version, one outstanding, and `p` needs degraded
    authority from the send of a degrading request until a later version is read. Controls for each part, exclusion
    argument, contract impact, preregistered runs. `Combined.tla:105` has a `NewS` self re-promotion defect; recorded,
    not fixed.
-   **Output, part B:** `spec/tla/LiveGrant.tla`, `live_grant_cfg.sh`, `live_grant_traces.sh`, twelve
    `LiveGrantTr*` traces (all 4/4, uncounted), and `docs/AFR_001_LIVE_GRANT_PREREG.md`. Four new protocol gaps
    LG-F1..LG-F4 with proposed rules. Two independent reviews; every finding fixed or recorded (prereg section 9).
    The first lanes did not complete in sizing; the counted plan uses nine single-feature lanes with a fixed
    depth-bounded fallback.
-   **Not accepted / not authorized:** A-1 and R8.0, LG-F1..LG-F4, the counted runs of both models, Y9-T (BLOCKED),
    Y10, Y6c-2, E32, Y4, Y7, W-1, W-2, W-3; D-02, R-23, O-FLOOR open; no X-2, R640, C++, Rust, wire format,
    migration, freeze. L-1 stays UNRESOLVED.
-   **Next action:** STOP for Codex and the owner.

### 2026-11-21 UTC --- Claude (Claude Code): Combined.tla NewS fix and the counted L-1 runs (model, docs)

-   **Trigger:** Codex's review of #180 (`docs/handoff/PR180_Codex_Review.md`; #180 merged 6289580), sections 1 and 3;
    the L-1 runs under the owner's standing instruction of 2026-11-19 16:06 UTC.
-   **Output:** `Combined.tla` `NewS` fixed (R2′ self re-promotion gave S = {}); V3 and M2b withdrawn and rerun: V3
    PASS (20.3 M), M2b no violation (22.1 M). Seven L-1 runs: L1-F, L1-Fi, L1-Fr PASS; three controls and the
    probe violated as expected. Evidence docs annotated; composition boundary recorded. Two independent reviews of
    the fix: no blocker. `docs/AFR_001_COMBINED_NEWS_FIX.md`, `spec/tla/l1_authority_cfg.sh`.
-   **Not accepted / not authorized:** A-1, LG-F1..LG-F4, the LiveGrant campaign and any composition model (wait for
    the build-versus-reuse decision), and everything Codex's section 9 lists.
-   **Next action:** STOP for Codex and the owner.

### 2026-12-07 UTC --- Claude (Claude Code): engineering and product-direction assessment (docs)

-   **Trigger:** Codex's review of PR #244 (`docs/handoff/TRACK_B_B2_Codex_PR244_Review.md` section 6).
-   **Output:** `docs/DIRECTION_COMPARISON_REPORT.md` (the report named in `docs/DIRECTION_COMPARISON_PLAN.md`
    section 5); a STATUS.md line. Every number checked against its record; an independent Opus review (8 major,
    17 minor, 5 unresolved) applied or recorded in its section 9.
-   **Found:** under plan section 6, Track A gives row 1 and Track B gives "no Track B conclusion" (B2 UNRESOLVED; B1
    never ran, and cannot change that row while B2 stays UNRESOLVED). No direction is supported.
-   **Recommendation (PROPOSED):** no new implementation commitment pending demand validation; SNC kept as preserved
    research; B1 deferred, not cancelled (a separate owner decision); a time-boxed demand investigation with criteria
    cody sets first (OD-P5); archive R640 raw evidence before any reinstall.
-   **Codex review of #246** (`docs/handoff/PR246_Codex_Review.md`): approved for documentation merge after
    corrections A (RS-02 gates B2, OB-02 diagnostic), B (undocumented demand is a gap, not absence), C (B1 separate);
    all applied. Merging adopts nothing.
-   **Not accepted / not authorized:** everything. No code, runs, R640 work, dependencies, ADR or contract change.
-   **Next action:** cody's three separate decisions (report section 7).

### 2026-12-07 UTC --- Claude (Claude Code): direction owner decisions and demand-check preregistration (docs)

-   **Trigger:** cody, 2026-12-07 04:14:59 UTC: "im going with your recs" on the three decisions of
    `docs/DIRECTION_COMPARISON_REPORT.md` section 7.
-   **Recorded:** `docs/handoff/DIRECTION_Owner_Decisions_20261207.md` (verbatim, coordinator's reading labelled):
    implementation commitments paused pending demand validation; B1 deferred, not cancelled; demand check approved in
    principle, criteria still cody's.
-   **Output:** `docs/DEMAND_CHECK_PREREG.md` (PROPOSED): areas P1-P4, interviewee definition, sample and time box,
    evidence grades E0-E3, per-area PASS/FAIL/UNRESOLVED, records kept anonymous (public repo), bias controls.
-   **Not authorized:** any interview or outreach before cody approves the criteria; any engineering scope.
-   **Next action:** Codex's review, then cody's approval of the criteria.

### 2026-12-10 UTC --- Claude (Claude Code): Rust-native engine core, slice 1 (code)

-   **Trigger:** cody, 2026-12-10 00:51 UTC: "Go." (`docs/handoff/RUST_Slice1_Owner_Decision.md`): lifts the
    2026-12-07 build pause and SNC-ADR-RUST-001's timing clause for this slice only.
-   **Output:** `rust/` (std only, no `unsafe`), its own CI workflow `.github/workflows/rust.yml`,
    `docs/WAL_FORMAT_V1.md` (WAL and superblock bytes, as built). Classified **REFINE**: same formats and semantics as
    the reference, plus C4 enforcement and a sync of recovered segments, which the C++ engine lacks.
-   **Evidence:** differential test against `snc_server --shards 1` (replies, restart state, Rust decoding the C++
    WAL; 60 seeds), torn-flush and corruption tests, SIGKILL rounds, 11 mutations caught. Not run: power loss
    (dm-log-writes), performance.
-   **Found in the reference:** none wrong; two reply details matched (refused creates report the minted ID; `durable`
    means the reply waited), one kept different (C++ runtime types 1 and 2).
-   **Not authorized:** later slices, contract changes, R640 runs, production dependencies.
-   **Next action:** coordinator's design review of the PR; the proposed slice order is in `rust/README.md`.

### 2026-12-10 UTC --- Claude (Claude Code): Rust-native core, slice 2a+2b (code)

-   **Trigger:** cody, 2026-12-10 04:13 UTC: "Yeah, continue with the Rust." Coordinator's order: server and
    dm-log-writes (U-2), C7 fault injection (U-6), then a benchmark.
-   **Output:** `rust/src/bin/snc_rs_server.rs` (wire protocol v0, one shard, batch then one commit then replies),
    `rust/tests/server.rs`, `rust/durability/rs.py` (snc.py's judge), `rust/durability/c7.py`, a `durability` job in
    `.github/workflows/rust.yml`. Classified **REFINE**. Differences D-6..D-8 in `rust/README.md`.
-   **Evidence:** dm-log-writes 20/20 marks, negative control 20/20 rejected; C7 with real kernel errors (EROFS after
    an I/O error, ENOSPC, rollover ENOSPC): abort, nothing acknowledged lost; with the flush error ignored the check
    fails.
-   **Not reached by a fault:** a sync failing after its write, later steps of segment creation, the open-time sync.
-   **Next action:** coordinator review of PR 254; then the benchmark (segment allocation modes, recovery time).

### 2026-12-10 UTC --- Claude (Claude Code): Rust-native core, slice 2c benchmark (exploratory)

-   **Output:** `rust/bench.py`, `rust/examples/{shard_bench,segment_bench}.rs`, an on-demand `bench` job in
    `.github/workflows/rust.yml`, `bench/results/rust-slice2-20261210/` (container and GitHub-hosted VM, two runs).
    Classified **KEEP** (measurement only; no engine change). Exploratory, not counted; no Rust-vs-C++ property claimed.
-   **Found:** disk-bound rows within noise (depth 1 shows the C++ 50 us group-commit timer); where the sync is not the
    limit the C++ engine did 3-19% more ops/s (it pipelines flushes, the Rust loop is lock step); recovery per record
    3-7% slower in Rust on the hosted VM; zero-filled segments 1.4-3x the 4 KiB commit rate, 39-250 ms to prepare.
    Rust/C++ differences now carry cody's five classes (`rust/README.md`); U-7 is pinned to the C++ behaviour by the
    differential test (specification gap).
-   **Next action:** stop. Further Rust slices wait for the Rust/C++ comparison plan and cody's authorization.

### 2026-12-11 UTC --- Claude (Claude Code): U-7 durable refusals, evidence and proposed contract

-   **Trigger:** Codex's review relayed by cody 2026-12-11, section 3 (U-7), steps 1-5. Classified **KEEP** (no
    engine change): docs, a crash repro and a Rust example.
-   **Output:** `docs/U7_REFUSAL_DURABILITY.md` (disposition, classification of every reply in both engines, prior
    art, PROPOSED contract R-U7-1..R-U7-5, latency reasoning, test plan); `experiments/u7_refusal_durability/`
    (fsfreeze power-loss repro over the wire); `rust/examples/u7_refusal.rs`.
-   **Found:** C++ answers `INSUFFICIENT_FUNDS` and `E_VERSION_CONFLICT` from state a crash then loses (3/3); the Rust
    `Shard` API does the same; `snc_rs_server` hides it only because it commits before answering. Adjacent: follow-ups
    run with `allow_undurable`, so a credit's `E_NOT_FOUND` on an undurable tombstone triggers a durable refund
    (inferred, not reproduced).
-   **Next action:** cody rules on R-U7-1..R-U7-5 after Codex reviews the text; Rust implements in its own authorized
    slice; C++ only after B1 closes.
-   **Revision 2 (Codex re-review, finding U7-A):** replies classified by code path: anything produced after the
    owner's lookup waits (request errors included); overload, no-memory and fenced stay immediate as non-outcomes that
    carry no object data (R-U7-4). New repros: request errors reveal an object whose create the crash loses; C++
    `E_OVERLOADED` carries an undurable version. Contract is now R-U7-1..R-U7-6, still PROPOSED.
-   **Revision 3 (Codex U7-B, U7-C):** `E_FENCED` is an unknown outcome, resolved only through the session or by
    reconciliation (R-U7-7). Overload probes show a post-lookup `E_OVERLOADED` reveals presence and the `validate`
    outcome even without data; M-U7 moves client mutation admission before the lookup (amends S1's R1 placement), every
    other post-lookup reply waits, and only a read's answer-wait refusal and `E_FENCED` stay immediate, each with a
    named permitted exposure (P-U7-1, P-U7-2; timing P-U7-3). Still PROPOSED.
-   **Merged** 2026-12-11 as `0765778` (Codex approved head `26f41a8`; reviews in `docs/handoff/PR258_Codex_Review.md`).
    cody's "Yes." 19:28 UTC: R-U7-1..7, M-U7, P-U7-1..3 accepted as DESIGN DIRECTION, not frozen
    (`docs/handoff/U7_Owner_Decision.md`). A-1 unresolved.

### 2026-12-11 UTC --- Claude (Claude Code): U-7 fixed in the Rust engine

-   **Area:** `rust/src/shard.rs` `execute`/`delete`. **REFINE** (the accepted U-7 direction; Rust is not part of B1).
-   **What changed:** every reply produced after the lookup, whatever its status, waits for the object's (or
    tombstone's) last write unless `allow_undurable`, or APPLIED on a mutation or delete (R-U7-1, R-U7-5); an
    opted-out one says `durable` only if what it observed was durable. Rust has no admission, overload or fencing
    replies, so M-U7 and P-U7-1/2 apply when Stage B adds them. Wire-visible: `snc_rs_server` refusals now carry
    DURABLE in default mode (timing unchanged, it commits before answering).
-   **Evidence/tests:** `rust/tests/u7.rs` (6 tests, all 6 fail on the old code); 11/11 negative mutations caught;
    the differential test compares statuses as before, checks Rust's flag against the rule and only counts the C++
    refusals that still answer at once (about 1,200 per 5,000 steps). Same-model adversarial review: no break; the
    `TypeMismatch` site cannot be tested until a second type exists.
-   **Next:** the C++ fix on its own branch, not merged until B1 closes.

### 2026-12-11 UTC --- Claude (Claude Code): ObjectID reuse after refused creates (AFR-R-34, investigation)

-   **Trigger:** cody's 2026-12-11 review, item 4 (U-5 residual after PR #257). Classified **KEEP**: docs, a Rust test
    file and a C++ experiment; no engine, format or contract change.
-   **Found (changes an assumption):** "IDs are never reused" (spec section 1, `docs/S1_ADMISSION.md` section 9) does
    not hold. A refused create reports its minted ID and leaves no WAL record. Reproduced: Rust and C++ after a damaged
    or lost newest superblock write; C++ also after a sync failover without lease blocks following a primary restart
    (no fault), and an acknowledged ID after a failover that lost its create (async, ungated sync degrade, a lost
    write on the standby). `docs/AFR_LEASE_REUSE.md`, AFR-R-34.
-   **Revision 2 (Codex ID-A, HOLD):** acknowledged-ID reuse is identity aliasing, not accepted loss; G-01 stays
    unweakened. Two decisions: M1 (a create answer carries the ID only with status OK) and L1 (a lease authority
    independent of the data: witness-quorum lease blocks for every replicated group, no promotion without a fresh
    block, recovery mints above every lease of its block found in the WAL). New: inside a lease block a lost
    superblock write aborts the restart or re-mints a deleted acknowledged object's ID (B3, B3d).
-   **Revision 3 (Codex ID-B, HOLD):** rev 2's WAL check withdrawn; the authority is the only source of non-reuse
    in a replicated group: every start as primary and every promotion takes a fresh block (proof and emulation on
    the unchanged engine, `docs/AFR_LEASE_REUSE.md` section 7.4). Obligations I-1 to I-5; B3d UNRESOLVED until I-1.
-   **Next action:** Codex re-review, then cody decides M1 and L1. No engine change before that; C++ stays pinned
    for B1.

### 2026-12-11 UTC --- Claude (Claude Code): U-7 fixed in the C++ engine (branch only, NOT merged until B1 closes)

-   **Area:** `src/core/shard.cpp` `run_exec`, `run_delete`, `OpCtx::local`, fencing. **REFINE** under the accepted U-7
    direction (`docs/handoff/U7_Owner_Decision.md`); C++ stays pinned for B1, so this waits on its branch.
-   **What changed:** every client reply after the lookup waits for what it observed (object or tombstone last LSN,
    raised by any object `local()` looked up) unless opted out (R-U7-1, R-U7-5); M-U7 moves client mutation and delete
    admission before the lookup (amends S1 R1 placement, noted in `docs/S1_ADMISSION.md`); the exchange-budget refusal
    waits; `E_FENCED` carries no version, app code or result (P-U7-2). Follow-ups (`client = false`) unchanged.
-   **Evidence/tests:** `tests/test_u7.cpp` U1-U9 (U1-U5 fail on main); crash repros 20/20 each with no violation
    (`experiments/u7_refusal_durability/output-cxx-fix.txt`); negative mutations in the PR. Same-model adversarial
    review: one real defect fixed (recovered objects have `last_lsn` 0, so refusals about them said not durable).
-   **Open:** no deterministic test reaches an `E_FENCED` waiter (P-U7-2 checked only if `check_fenced` sees one); a
    client-run unlogged MUTATE would still answer at once (none is reachable today); A-1 untouched.
### 2026-12-11 UTC --- Claude (Claude Code): AFR-R-33 end-to-end proof and correction design

-   **Trigger:** cody's pasted Codex review of PR #257, section 2 (AFR-R-33 highest priority). Docs and experiment only.
    Classified **KEEP** (no engine change; C++ stays pinned for B1).
-   **Found (FACT, real primary and standby, 4 variants, deterministic):** a torn transfer group reaches a lagging standby
    through disk catch-up. The promoted standby serves b's credit without a's debit, and in the sync case it loses a later
    write that it had durably acknowledged (the version rule skips it). Failback passes the tail-CRC check silently.
    Root cause: `read_stream_range` has no group rule, and `scan_stream`'s `last_lsn`/`last_crc` count dropped records.
-   **Output:** `docs/AFR_R33_DISPOSITION.md`, `experiments/afr_r33_torn_group/standby_divergence.py`.
-   **Recommended (design only):** retire and fence. One group-aware cursor for both readers, so catch-up across a dropped
    group fails closed into reseed. No LSN rewind or reuse (PostgreSQL's 2021 contrecord bug is the cautionary prior art).
    The tail is set only from complete groups. No format or wire change.
-   **Next action:** cody decides whether the C++ fix slice runs after B1 (recommended) or as a pin exception.
-   **Revision 2 (Codex R33-A):** the tail rule `applied_lsn == last_lsn` was unsound: it holds when a discarded group sits
    below a later good record (case 3 reproduced: a reconnect with an equal final CRC is accepted silently). The gate is now
    the recorded hole set `H`, recomputed from the retained segments (no format change). While `H` is non-empty every standby
    of the shard reseeds, and a directory with holes refuses `--standby`. Divergence the pre-fix engine already created is
    undetectable without a format change: operator reseed rule, a decision for cody.
-   **Revision 3 (Codex R33-B):** rev 2 released its gate when a checkpoint passed the hole. Reproduced on today's engine
    (`codex6`): the hole is reclaimed, the primary restarts clean, and the unreseeded standby rejoins with an equal CRC and
    serves 1005 when promoted. The design now forks a durable random history ID (`DIR/history`) whenever recovery discards
    a group. The ID is compared in `Hello` and obtained only by seed (or by an empty directory). Every existing standby
    reseeds once at migration. This needs cody's yes for the wire and on-disk additions. Prior art: PostgreSQL timelines,
    Oracle RESETLOGS incarnations.

### 2026-12-11 UTC --- Claude (Claude Code): AFR-R-33 fix implemented on a branch (not merged)

-   **Trigger:** cody's "Yes." (`docs/handoff/AFR_R33_Owner_Decision.md`): rev 3 as a design direction; build it on a
    branch, merge only after B1 closes. Classified **REFINE** (recovery, catch-up, handshake, seed; new `DIR/history`,
    `SNCREPL2`, `SNCSEED2`). C++ on main stays pinned for B1.
-   **What:** one segment walker under both readers (cut groups never shipped; ranges touching one refused);
    `StreamScan::holes`; a durable random history ID forked when recovery drops a group, compared in `Hello`, carried by
    the seed; a non-empty standby with no history refuses to start; an empty one adopts. Differences from the design:
    `docs/AFR_R33_DISPOSITION.md` 5c.
-   **Evidence:** `test_afr_r33` (C++) and `test_afr_r33_proc` (processes) pass; the process test fails on main; 11 of 11
    mutations caught. A three-way review found three majors (fixed, with T6b, T10 and T11 added). ASan/TSan not run yet.
-   **Next action:** three-way review, CI, then wait for B1 to close. AFR-R-33 is not called fixed before independent
    verification; AFR-D-02 stays open.

### 2026-12-14 UTC --- Claude (Claude Code): AFR-R-40, clients deleting system objects

-   **Trigger:** Claude Duet's outside review (cody, 2026-12-14). Classified **KEEP** (a defect fix; no wire, format,
    replication or contract change).
-   **Found (reproduced 3 of 3 each at `fc2a6f42`, real `snc_server`):** `run_delete` had no type check, so a client
    DELETE of its `System.Session` made a resent sequenced deposit apply twice (kept across restart), and of a
    destination's `System.SlotState` left a moved slot unserved after restart. IDs come from INDEX on the system
    indexes or from probing IDs next to a known one (lease + sequence). EXEC, CREATE, follow-ups and MULTI could not
    reach them (three-way review, probes run). Rust has no system objects.
-   **Fix:** a client delete of `type_id < 256` answers `E_UNKNOWN_OP` (after the lookup, waits per U-7; session expiry
    stays internal); `index_lookup` of a system index answers `E_BAD_ARGS`. Not retroactive.
-   **Evidence:** `tests/test_system_objects.py` fails on main; 18 mutations caught; repro in
    `experiments/system_object_delete/`. Recorded, not changed: existence oracle, `client_id` takeover (AFR-R-21,
    G-23), `OpCtx::local` accepts system types.
-   **Review:** Codex APPROVED at `84ce492b` (2026-12-14). Open follow-ups, not started: Duet's S2/S5 as
    regressions; the reserved-object invariant in the register; `OpCtx::local` for reserved types.

### 2026-12-14 UTC --- Claude (Claude Code): AFR-R-40 follow-ups (Codex's three)

-   **Trigger:** Codex's open follow-ups on #286, started on the coordinator's go. Classified **KEEP** (tests, a handler
    contract check and a register row; no wire, format or replication change).
-   **Done:** `test_system_objects` gains `failover` (Duet S2: Session DELETE refused at a sync primary, which is
    killed; the resend to the promoted standby is replayed, +100 once) and `sealed` (Duet S5: the source's SEALED
    SlotState DELETE refused; after a source restart it stays sealed, writes `E_MIGRATING`, and the move finishes DONE
    with the balance intact). `OpCtx::local` of a system type is a handler contract violation (abort; `test_transfer`
    `local_system_type`). The three-way review found an application could register its own READ/MUTATE op on a
    system type and run it on a Session (reproduced): `Registry::add_op` now refuses reserved types; the runtime uses
    `add_system_op`. Register: AFR-G-65, runtime-reserved objects change only by runtime-authorized paths.
-   **Evidence:** with the #286 delete check removed, `failover` and `sealed` fail; without the `local()` check,
    `local_system_type` fails; without the `add_op` check, its new case fails. A reviewer with `refused()` relaxed
    showed both new scenarios still fail on the real consequence (double apply 3/3; source unsealed 3/3).

### 2026-12-14 UTC --- Claude (Claude Code): AFR-R-41 to AFR-R-45, Duet's five unrouted findings verified

-   **Trigger:** Claude Duet's investigation branch (`claude/investigation-review-2026-12-14`), F3, F4, F5a, F5b, F6.
    Classified **KEEP** (docs and reproducers only; no engine change).
-   **Found (real processes, own reproducers, 3 of 3 each at `61e5b3d`):** all five reproduce. R-41 unread answers:
    bounded per connection (24-28 MB) but not in total, and a shard core spins while they wait. R-42 a bare connect to
    the replication port drops the primary's link; sync writes stall, no acked write lost. R-43 half-close loses write
    answers (all applied; Duet's "19 created" was a count timing artifact). R-44 sequenced flag with a short prefix or
    `client_id` 0 runs unsequenced (resend applies twice). R-45 a refused `--standby` start demotes a primary's
    directory, also before #279. Rust: R-43, R-44 not shared; one non-reading client stalls the whole Rust server.
-   **Evidence:** `docs/AFR_R41_R45_DUET_FINDINGS.md`, `experiments/afr_r41_r45/` (`run.sh`, `output_61e5b3d.txt`).
    One Opus reviewer tried to refute each claim: all reproduced claims hold; it corrected the F6 attribution (AFR-R-35,
    not D7), showed the F6 pre-check fix leaves later failures (listen) demoting, and found the R-41 CPU spin.
-   **Next action:** each fix is its own slice (all five recommended as plain defects); none started.

### 2026-12-14 UTC --- Claude (Claude Code): AFR-R-36 index lookups answer from undurable writes (evidence, no fix)

-   **Trigger:** cody relayed an outside review ("Claude Duet"); its first finding. Classified **KEEP** for now: docs and
    experiment only, because every fix decides CORE_CONTRACTS R-5, which is UNDECIDED.
-   **Found (FACT-RUN, real `snc_server`, power-loss image by `fsfreeze`, 3 of 3 each):** an undurable delete, email
    change or plain deposit on alice makes `INDEX alice@x` answer no entry; after the crash the index finds her. Root
    cause: removals take effect at apply, and `index_find` hides any object whose newest state is undurable. The U-7
    inventory excluded index lookups on the premise that they hide undurable states; that holds for additions only.
-   **Output:** `docs/AFR_R36_INDEX_DURABILITY.md`, `experiments/index_removal_durability/`.
-   **Next action:** cody picks A (latest durable state), B (U-7 wait, recommended) or C (document). Then a C++ slice.

### 2026-12-14 UTC --- Claude (Claude Code): AFR-R-36 bounded design for durable index lookups (for review)

-   **Trigger:** cody chose the U-7 rule as the direction and asked for the minimal design and its cost before any
    implementation (`docs/handoff/AFR_R36_Owner_Decision.md`). Classified **REFINE**, design only.
-   **What:** `docs/AFR_R36_INDEX_DESIGN.md` D1-D7: a per-shard pending-change table per key (inserts and removals,
    hash map plus LSN queue), per-slot state LSNs, a wait LSN from `index_find`, answer the observed state once durable
    (no re-evaluation), GATHER/REMOTE waiters, admission, no IDs on partial failure, fencing incl. withdrawn serving
    shards. Prior art: PostgreSQL index visibility, CockroachDB intents, controlled lock violation.
-   **Evidence:** prototype `claude/afr-r36-index-prototype` (3aa1261, not for merge): U11 9/9 mutations, repro 9/9
    withheld; three-way QA found an undurable slot seal hole, a withdrawn-shard serving hole and a linear scan cost,
    all folded into the design.
-   **Next action:** cody reviews the design (and Codex). R-5 and AFR-G-29 unchanged.

### 2026-12-14 UTC --- Claude (Claude Code): AFR-R-37 history-file stream count hangs startup (fix, not merged)

-   **Trigger:** cody relayed an outside review ("Claude Duet"); its second finding. Classified **KEEP** (a counter
    width in `open_history`; no format, wire or contract change).
-   **Found (FACT-RUN, real `snc_server`, 3 of 3):** a `DIR/history` with a valid CRC and 65536 streams makes startup
    spin forever with the client listener open; 65535 starts; 65537 is refused as damaged. Root cause: a `u16` loop
    counter over `forked_through`, which `read_history` allows to hold 65536 entries. Only damage or tampering writes it.
-   **What:** `open_history`'s three loops count with `std::size_t`. Adversarial QA disproved the first version's claim
    that the two `top_hole` loops were unreachable: a torn group in `wal/s65535`, listed through `wal/s-01` (`atoi`),
    hangs a shard-count change the same way.
-   **Evidence:** `test_afr_r33` T15 (65536-entry history, stale entry 65535 cleared) and T16 (the `s-01` path), each in
    a child under a 20 s alarm; restoring `u16` on any of the three loops, or capping the first at 65535, fails them.
    `experiments/history_count_wrap/` before and after.
-   **Also found by QA, recorded only:** AFR-R-38 (stream names parsed with `atoi`), AFR-R-39 (`read_file` loads a huge
    metadata file before checking its size: killed for memory instead of refused).
-   **Next action:** none for R-37; Codex APPROVED at 00ceb04 (2026-12-15), merged after main was merged in and the
    suites rerun. R-38 and R-39 stay open as their own slices.

### 2026-12-15 UTC --- Claude (Claude Code): AFR-R-36 durable index lookups, C++ fix (for review, not merged)

-   **Trigger:** cody approved D1-D7 as one slice (2026-12-15 00:41 UTC, `docs/handoff/AFR_R36_Owner_Decision.md`).
    Classified **REFINE** (index visibility under the existing U-7 waiters; no format, wire or contract change; R-5
    and AFR-G-29 unchanged).
-   **What:** pending table of undurable index removals and slot-state writes; `index_find` returns a wait LSN; own
    and remote lookup parts held as GATHER/REMOTE waiters; every ID the gathering shard keeps while a part is
    outstanding is charged to the waiter budget, and so is the gather itself (Codex HOLD at bd694cc7, Duet note at
    fd13802, both fixed); no IDs on any non-OK answer; a
    withdrawn serving shard answers E_FENCED. Differences from the design and their reasons:
    `docs/AFR_R36_INDEX_DESIGN.md` section 8.
-   **Evidence:** `test_u7` U11-U18, `test_index_crash` (10 crash scenarios), `test_index_wire` failover; 19 of 23
    mutations caught (the 4 missed were redundant entries, removed); preregistered CP-1A index-mix comparison PASS
    (`experiments/index_removal_durability/perf/`); three-way QA, two holes fixed with regressions.
-   **Next action:** Codex and Duet review the exact head; merge only after both approve it.

### 2026-12-15 UTC --- Claude (Claude Code): AFR-R-36 C++ fix merged (#309)

-   **What:** #309 squash-merged as 141cc6c7 at approved head ccb80b07 (Codex and Duet APPROVE at that SHA; code
    identical to 381ffd3d). cody accepted the D6 refinement and the gather charge (filed verbatim in
    `docs/handoff/AFR_R36_Owner_Decision.md`).
-   **Evidence:** at 381ffd3d's code, release, ASan+UBSan and TSan fast suites 64/65 each (only `test_pilot`), 0
    sanitizer reports; CI fast tests green on ccb80b07.
-   **Next action:** register row AFR-R-36 is FIXED. CORE_CONTRACTS R-5 and AFR-G-29 still carry the old wording;
    updating them to the U-7 rule is a separate docs step for Codex and cody.

### 2026-12-15 UTC --- Claude (Claude Code): AFR-D-07 port authentication, slice S1 (for review, not merged)

-   **Trigger:** cody "Yes" 2026-12-15 22:30 UTC to PA-1..PA-6 (one-year certificates) and the OpenSSL policy
    (newest patched upstream 3.5 LTS, rechecked per build). Classified **REFINE** of every member and witness
    channel; frames, on-disk formats and frozen contracts unchanged. Design rev 6 records the decisions, Codex's PA-2
    findings (RFC 9846, release policy) and the as-built notes (section 17).
-   **What:** mutual TLS 1.3 (static OpenSSL 3.5.10, `tools/build_openssl.sh`, cached in CI) on replication, seed,
    node links and witness channels; URI names `snc://cluster/role/name`, ALPN per channel, expected names on every
    dial (`NAME@HOST:PORT`), quorum credit by verified name, Paxos acceptor verbs member-only, handshakes on one
    non-shard thread, the 5.4 pending pool on every member listener. Plaintext mode binds and dials loopback only
    (all C++ connect paths and `snc_rs_server`). TLS mode: no client listener, `--port`/`--admin-port`/`--rejoin`,
    witness node watching and `snc_ctl move` refused. `tools/snc_certs.sh` issues certificates.
-   **Found and fixed while testing:** the witness's member-only check read a two-word verb, so an operator's
    `PREPARE`/`ACCEPT`/`COMMIT` passed; `test_port_auth` A2 caught it.
-   **Assumption change for other agents:** without `--tls-dir`, `--host 0.0.0.0` or any off-loopback peer now
    refuses start; multi-machine runs (lab.py, R640 cards) need TLS mode, which has no client or admin port until
    S2/S3.
-   **Open:** the delayed-second-flight, withheld-Hello and partial-ClientHello stray cases of section 13 are not
    built and stay UNRESOLVED; A8 is a liveness check that also passes under the old eviction rule.
-   **Next action:** Codex and Duet review the exact head; merge only after both approve with full gates green. S2
    and S3 need cody's separate yes.

### 2026-12-16 UTC --- Claude (Claude Code): AFR-D-07 port authentication, slice S2 (for review, not merged)

-   **Trigger:** S1 merged (#332, 9fef56f); cody "Yes." 2026-12-16 11:58 UTC to step 2 (admin and failover ports).
    Classified **REFINE** of the admin channel; verbs, frames, formats and frozen contracts unchanged.
-   **What:** the admin port is TLS in TLS mode (`tls::Acceptor` for members and operators before the half-read
    set; pending ciphertext drained before a reply counts as sent; K0 kept connections off in TLS mode; `HEALTH`
    shows `cert_days`). Every admin dial checks the expected name: map nodes as `node-<NodeID>` (registered on each
    map read), `--rejoin STANDBY_PORT,NAME@HOST:ADMIN,NAME@HOST:SEED`, witness `--primary`/`--standby`/`--group`
    as `NAME@HOST:ADMIN`. `--admin-port`, `--rejoin`, witness node watching and `snc_ctl move`/`backfill` now run
    in TLS mode; `--port` and the C++ clients stay off until S3. Design section 18.
-   **Found and fixed:** threads started inside `tls.cpp` (before `snc_server` blocks its signals) could take the
    process's SIGUSR1 or SIGTERM: `PROMOTE` killed the standby. They now start with every signal blocked. The same
    race existed for SIGTERM in S1, uncaught. Also `TCP_NODELAY` on `ha::ask` (a 40 ms Nagle wait per TLS request).
    Duet F1 (an unauthenticated handshake flood forced a false failover): `tls::Acceptor` keeps 4 handshake slots
    for addresses named by `tls::expect` and 4 for all others (B6). Operators at unknown addresses stay mostly
    locked out during such a flood (section 18).
-   **Assumption change for other agents:** in TLS mode `--rejoin` and watched nodes need names; a TLS map node's
    certificate must be `node-<NodeID>` for its admin port to be reached.
-   **Evidence:** `tests/test_port_auth_admin.py` B1-B4, `test_port_auth` A5 updated; suites in the PR.
-   **Next action:** Codex and Duet review the exact head; merge only after both approve with full gates green. S3
    needs cody's separate yes.

### 2026-12-16 UTC --- Claude (Claude Code): AFR-D-07 port authentication, slice S3 (for review, not merged)

-   **Trigger:** S2 merged (#344, ddc8632); cody "Yes." 2026-12-16 20:38 UTC to S3 (client port, C++ clients and
    tools, Python harness, all-TLS CI run, cost check with limits 10% throughput / 10% p99, loopback first).
    Classified **REFINE** of the client channel; frames, verbs and frozen contracts unchanged.
-   **What:** the client port is mutual TLS in TLS mode (`ConnSet` behind a `tls::Acceptor`, client and operator
    roles; opened only with `--port` or a map client port). `net::dial` checks the server is a cluster member;
    `net_bench` and `snc_load` take `--tls-dir` with `--cluster-name`. Design section 19.
-   **Found and fixed:** the handshake thread inherited shard 0's CPU (started from the first accept), so a
    ClientHello flood starved shard 0 (0.2x, p99 ~10 ms). Threads `tls.cpp` starts take the CPUs of `tls::init`.
-   **Evidence:** `tests/test_port_auth_client.py` C1-C4; `bench/tls_cost.py`, results in
    `bench/results/tls-cost-devvm-20261216` (TLS 0.93x ops, 1.05x p99).
-   **UNRESOLVED:** under the flood established clients still lose (0.77x, 3.1x p99 vs plain under the same flood) on
    the 4-vCPU dev VM; whole suite in TLS mode not done (design 19).
-   **Review round 1 (Codex HOLD B1-B3, Duet F1 at `85783cc`):** B2 reproduced and fixed (`net::Client` sent 64 KiB
    per poll with nothing answered; now sends until the socket is full and waits for EPOLLOUT; `test_tls_write`).
    B3 mitigated (TLS threads avoid CPUs a shard is pinned to, affinity errors logged, 16 accepts a poll). F1 fixed:
    strangers' pool 64, at most 4 per address (C5; Duet's probe 26/26 from 17/191). Flood cost re-measured worse
    (0.68x, 4.1x p99): open limit for cody. All-TLS suite moves to a stacked PR.
-   **Next action:** Codex and Duet review the exact head; cody decides on the flood limit (kTLS, R640, or revised
    acceptance each need his yes).

### 2026-12-27 UTC --- Claude (Claude Code): AFR-R-06 sessions opened by OPEN (S1 PR #706, S2 docs)

-   **Classification:** REFINE of the retry contract (CORE_CONTRACTS 7 and 10). The wire changes (OPEN kind 7, 24-byte
    sequenced prefix, `E_SESSION_EXPIRED` = 20); the durable format does not.
-   **Owner decision:** cody "Yes to all 5." (SE-1..SE-5), 2026-12-27 02:10 UTC,
    `docs/handoff/AFR_R06_Owner_Decision.md`.
-   **Changes assumptions:** a client no longer picks `client_id`; `enable_session()` takes no ID; `net_bench
    --session` is a switch. A sequenced request whose session is not held is refused, never run; the client reports it
    in doubt. Expiry waits one TTL of `CLOCK_BOOTTIME` after a start or promotion. Upgrade is a cutover.
-   **Evidence:** PR #706 (suite 108/108, `experiments/afr_session_expiry/session_open.py` and `legacy_session.py`,
    five mutants caught).
-   **Next action:** Codex and Duet review #706 and this docs PR; merge #706 first.

### 2026-12-27 UTC --- Claude (Claude Code): two copies before OK under witnesses (AFR-R-58; PRs #717, #719, #721, S4 docs)

-   **Classification:** a DEFECT against the accepted `m = 2` default (PR148 section 3), fixed. No wire, disk or
    witness-format change.
-   **Owner decisions:** cody, 2026-12-27: TC-1 to TC-5 accepted, TC-6 deferred
    (`docs/handoff/TC_Two_Copy_Owner_Decision.md`); build go TB-1 (`docs/handoff/TC_Build_Go.md`).
-   **Changes assumptions:** a primary under witnesses never answers a DURABLE write OK alone, a resend of a recovered
    one included. After a failover no write is answered
    until the failed node rejoins, so every script and test must bring it back before it writes. `--witness` needs
    `--replica-of`, on a standby too. A waiting write is in the primary's log and is in doubt for its client.
-   **Not verified:** `lab.py` p5 with a crash and `soak`; several machines; the R640.
-   **Next action:** Codex and Duet review; merge in the order #713, #714, #717, #719, #721, then this one.

### 2026-12-27 UTC --- Claude (Claude Code): plan to finish the Rust engine (docs only, PROPOSED)

-   **Request:** cody, 2026-12-27 13:11 UTC: when will the Rust implementation be finished.
-   **What:** `docs/RUST_BUILD_PLAN.md`: inventory, stages 0 to 5 with exit criteria, ledger of C++ fixes Rust must
    meet, C++ rule, estimate, decisions RB-1 to RB-8. Once accepted, it replaces the build order of
    `docs/RUST_CXX_COMPARISON_PLAN.md`; that plan's measuring rules stay.
-   **Found:** Rust starts empty, without an error, when its only WAL segment has a noncanonical name
    (`rust/src/wal.rs:153`); C++ refuses since #382. Not changed here; Stage 0 of the plan.
-   **Requirement added (cody, 13:27 UTC):** Rust "must match current C++ in every way"; read as same behavior and
    guarantees, known defects fixed in both (RB-8). Section 10 covers the Rust Anything project he named.
-   **Next action:** Codex and Duet answer RB-1 to RB-8; then cody. No Rust code before cody's go.

### 2026-12-27 UTC --- Claude (Claude Code): a cut-off primary's refusal leads to a double apply (AFR-R-61, evidence and PROPOSED design)

-   **What:** `docs/AFR_STALE_REFUSAL.md`, `experiments/afr_stale_refusal`, register row AFR-R-61. No engine change.
-   **Found:** the follow-up gate and the near-create replay answer before the authority check of the primary lease.
    Above the gate a cut-off primary answers plain `E_OVERLOADED`, and `net::Client` applied deposits twice.
-   **Changes assumptions:** until a fix, a plain `E_OVERLOADED` from a pair with witnesses does not prove "not applied" after a failover.
-   **Not verified:** clustered groups, separate machines, the R640; the old-connection case in section 8 of the design.
-   **Next action:** Codex and Duet answer RA-1 to RA-6; then cody. No engine code before cody's go.

### 2026-12-27 UTC --- Claude (Claude Code): a returned standby takes on its primary's term (AFR-R-60; PRs #734, #735, #739, #748, T3 docs)

-   **Classification:** a DEFECT, fixed in C++. No wire, disk format or flag change; one replication receiver rule
    changes.
-   **Owner decisions:** cody, 2026-12-27: ST-1 to ST-3 (`docs/handoff/AFR_R60_Owner_Decision.md`), build go ST-4
    (`docs/handoff/AFR_R60_Build_Go.md`).
-   **Changes assumptions:** a standby stores its primary's newer term before it answers, so the term in a directory
    does not say how far that copy got. `Engine::promote(term)` runs only own term + 1. The highest term is 2^64 - 2, in
    the engine and the witness.
-   **Evidence:** `experiments/afr_standby_term/output_after.txt`: the four ways to return are promoted 12 of 12; without
    witnesses one primary, 3 of 3.
-   **Not verified:** old and new witnesses mixed; several machines; the R640.
-   **Next action:** Codex and Duet review the T3 docs; then the ST-3 runbook PR.

### 2026-12-27 UTC --- Claude (Claude Code): AFR-R-61 fixed in C++; AFR-R-62 found

-   **What:** RA-1 to RA-4 accepted, RA-6 build go (`docs/handoff/RA_Stale_Refusal_Owner_Decision.md`). Three conditions in
    `src/core/shard.cpp`; `test_two_copy` `t11`, `test_resend_refusals`; `RETRIES.md` and `CORE_CONTRACTS.md` corrected.
-   **Found:** AFR-R-62, open: a late first copy of a request runs after its resend was refused as overloaded, by a primary
    with authority and without a failover (`experiments/afr_stale_refusal/late_copy.py`).
-   **Not verified:** clustered groups with real processes, separate machines, the R640; AFR-R-62 with `net::Client`.
-   **Next action:** Codex and Duet review; a design for AFR-R-62.

### 2026-12-27 UTC --- Claude (Claude Code): a late first copy runs after its request was refused (AFR-R-62, evidence and PROPOSED design)

-   **What:** `docs/AFR_LATE_COPY.md`, `experiments/afr_late_copy`. No engine change.
-   **Found:** `net::Client` applied one deposit twice without a failover; a withdrawal refused for lack of funds ran later.
-   **Changes assumptions:** any refusal that the session does not record, not only `E_OVERLOADED`, is no proof of "not applied"
    while an earlier copy is unanswered.
    `net::Client`'s primary probe does not recognize a clustered standby with `--standby-reads`.
-   **Not verified:** real packet delay, separate machines, the cost of the proposed check.
-   **Next action:** Codex and Duet answer LC-1 to LC-5; then cody. No engine code before cody's go.

### 2026-12-27 UTC --- Claude (Claude Code): AFR-R-62 fixed in C++

-   **What:** LC-1 to LC-5 accepted (`docs/handoff/LC_Late_Copy_Owner_Decision.md`). A shard runs a session only from its newest
    connection (`Shard::newest_connection`); `net::Client` sends a null `DELETE` on every shard's connection and nothing more
    until a primary's answer. Tests: `test_late_copy`, `test_two_copy` `t12`.
-   **Changes assumptions:** a session used on two connections at once now has the older one closed. With `net::Client` and
    upgraded nodes, a refusal the session does not record means that the request will never run. Other clients keep the IN-DOUBT rule.
-   **Not verified:** real packet delay, separate machines, the R640.
-   **Next action:** Codex and Duet review; then cody's merge.

### 2026-12-28 UTC --- Claude (Claude Code): Rust Stage 0a and Stage 1 built, one node with several shards

-   **What:** `docs/RUST_STAGE1_RESULT.md` (PROPOSED, with questions S1-1 to S1-8). PRs 743, 744, 746, 747, 749, 770 to 777, 784,
    791, 794, then corrections and tests in 802, 810, 814, 816, 820, 822. `snc_rs_server` runs 1 to 256 pinned shards, on disk or in memory, with C++'s command line, wire answers, admission
    limits, admin port and start-up refusals. No contract, disk format or wire change; the C++ engine is unchanged.
-   **Changes assumptions:** every Rust ObjectID comes from a block of the named authority. The local counter is gone, and a
    directory that used it is refused. Nothing unknown on disk is skipped. What is not built is refused by name, exit 3.
-   **Plan correction:** opening a C++ directory with Rust moved to Stage 2: C++ checkpoints every new directory at first start.
-   **Found:** AFR-R-63, AFR-R-64, and three C++ defects in the plan's ledger (section 5). None corrected in C++.
-   **Not verified:** power cut on real hardware, the R640, any counted speed comparison.
-   **Next action:** Codex and Duet review the result; then cody's answers and the go for Stage 2.

### 2026-12-29 UTC --- Claude (Claude Code): Rust Stage 2 built, durable state on one node

-   **What:** `docs/RUST_STAGE2_RESULT.md` (PROPOSED, with questions S2-8 to S2-13). PRs 834, 837, 840, 843, 845, and tests in
    851, 852, 857. `snc_rs_server` takes checkpoints, deletes covered log, and starts with another number of shards. No
    contract, disk format or wire change.
-   **Changes assumptions:** a directory can go from C++ to Rust and back. Rust refuses a log that lost its end, a first
    segment or a stream; C++ does so with PR 849, which needs both reviews and cody's merge tap.
-   **Not verified:** power cut on real hardware, the R640, any counted speed comparison.
-   **Next action:** Codex and Duet review 849 and the result, Duet 857; then cody's answers and the go for Stage 3.

### 2026-12-29 UTC --- Claude (Claude Code): Rust Stage 3 design

-   **What:** `docs/RUST_STAGE3_DESIGN.md` (PROPOSED, with questions S3-1 to S3-4) and `experiments/rust_stage3_entry/`. No
    engine code. Stage 2 is merged: PRs 849, 857 and 858.
-   **Found by running C++:** a session answers "OK, replayed" to another request under its last number (AFR-R-05), and a
    transfer is refunded because of a delete that a crash then loses (X-21, inferred until now). No money is lost.
-   **Proposes, if accepted:** a request hash in a field of the session record that is zero today, and a refund that waits
    for the delete, both in both engines.
-   **Next action:** Codex and Duet answer S3-1 to S3-4; then cody's answers and the go for Stage 3's code.

### 2026-12-30 UTC --- Claude (Claude Code): Rust Stage 3 built, everything one node offers

-   **What:** `docs/RUST_STAGE3_RESULT.md` (PROPOSED, with questions S3-7 to S3-10). PRs 868 and 874 in C++, 869 to 872, 875,
    877, 881 and 884 in Rust. `snc_rs_server` has sessions, the email index, transfers and their limits, the whole admin
    port of one node, backup and restore.
-   **Changes assumptions:** in both engines a repeat is bound to its request (AFR-R-05), a refund waits for the delete it
    was decided on (X-21) and always has room (S3-6), and a received transfer ends with its source (S3-5).
-   **Not verified:** power cut on real hardware, the R640, any counted speed comparison. 113 rows of the list are partly
    shown, 57 are not in Rust.
-   **Next action:** Codex and Duet review the result; then cody's answers, the go for Stage 4's design, and one more PR
    for 50 open rows.
