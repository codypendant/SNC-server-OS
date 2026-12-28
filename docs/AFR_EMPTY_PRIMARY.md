# AFR-R-59: a primary restarted on an empty directory hides the group's data

Status: ED-1 to ED-4 **ACCEPTED** and built in C++, ED-5 deferred (2026-12-27,
`docs/handoff/AFR_R59_Owner_Decision.md`).
**ED-7** (section 6.1) was approved by cody at 22:33 UTC the same day and is built. Sections 1 to 3 describe the code
before the fix.

Labels: **FACT-RUN** (run here, `experiments/afr_empty_primary/`, main `b550718`, C++), **FACT-SRC** (read in the code
at that commit), **EXT** (another system's documentation, cited), **INF** (inferred, not run), **UNRESOLVED**.

## 0. Summary and owner decisions

A primary loses its data disk, or starts before the disk is mounted. Its data directory is empty. SNC then treats it
as a brand-new primary: it creates an empty database under the group's own identity and serves it. Accounts that were
acknowledged on two copies answer "not found".

The good copy is still on the standby, but the standby is locked out, and the primary's log tells the operator to
reseed it. Following that advice erases the last good copy (3 of 3).

At default settings it needs a second event besides the lost disk: a power loss that restarts both nodes (3 of 3), or
a standby that was recently away (3 of 3). With the lost disk alone, the failover wins the race, 10 of 10, but only by
timing. SNC promises that an acknowledged write held by two copies survives the loss of the primary's disk (AFR-G-13).

The witnesses already know that the group had a primary. The restarted node does not ask them when its directory is
empty. The fix is to ask, and to refuse to start.

| # | Decision | Recommendation |
|---|---|---|
| ED-1 | Record this as defect **AFR-R-59** against AFR-G-13. | Yes |
| ED-2 | The rule: under `--control` and `--witness`, an empty directory may start as primary only when a majority of the witnesses answers that this group never had one. Otherwise the node does not start (section 4). | Yes |
| ED-3 | A new exit status **12** for "the witnesses name this node primary, but its directory is empty". Status 6 stays for "they name the other node", and 5 for "no majority answered". | Yes |
| ED-4 | Runbook: add this case, and correct step 4 of "Restart yield and promotion proof", which does not work as written under `--control` (section 5). Goes with the build. | Yes |
| ED-5 | Groups under `--control` **without** witnesses have the same defect (3 of 3) and nothing to ask. Closing it needs a mark in the placement map, a format change. Leave it open in the register. | Defer |
| ED-6 | Build go for ED-2 to ED-4: one PR, C++ `snc_server` only. | Given |
| ED-7 | The primary of a new group acknowledges nothing until a witness majority has recorded it (section 6.1). | Given, as its own PR |

**What the fix touches.**

| | |
|---|---|
| Client wire protocol | no change |
| Replication protocol (SNCREPL6) | no change |
| Witness protocol | no change; uses the existing `SLOT` read |
| Disk, WAL, checkpoint and map formats | no change |
| Flags | none added or changed |
| Accepted or frozen contracts | no text changes; it makes AFR-G-13 hold in one more case. Exit statuses are operator-visible: one is added |
| Files | `tools/snc_server.cpp`, one new test, `docs/REPLICATION.md`, the register |
| Engines | C++ only. Rust has no replication and no control plane |
| Existing data directories | none. A directory with a superblock takes today's path unchanged |

## 1. What happens (FACT-RUN)

Real processes: three witnesses, two sync pairs under `--control`. One account is created and credited, its balance is
acknowledged, and the witnesses record READY. Then node 1, the primary, is killed and its directory moved away.

| Case | Failover timeout | Result |
|---|---|---|
| `both`: power loss, both nodes restart, node 1 empty | 1000 ms (default) | **not served, 3 of 3** |
| `degraded`: standby down and NOT READY recorded, then node 1 emptied, then the standby returns | 1000 ms (default) | **not served, 3 of 3** |
| `reseed`: `both`, then the standby reseeded as the log asks, then node 1 lost | 1000 ms (default) | **gone from both nodes, 3 of 3** |
| `empty`: only node 1 dies and restarts at once | 1000 ms (default) | served, 10 of 10: the standby was promoted first |
| `empty`, same | 3000 ms | **not served, 3 of 3** |
| `rejoin`: `empty` with `--rejoin` | 3000 ms | **not served, 3 of 3** |
| `nowitness`: `empty` on a pair without witnesses | none | **not served, 3 of 3** |
| `intact`: control, node 1 keeps its directory | 3000 ms | served, 3 of 3 |
| `static`: `empty` on a witnessed pair without `--control` | 3000 ms | old data never denied, 3 of 3: node 1 answers `E_STALE` |

- The emptied node answers `E_NOT_FOUND` for the acknowledged account about 1.2 s after its start, and acknowledges
  new creates. Putting the old directory back (`putback`, 3 of 3) brings the old account back and loses the account
  acknowledged in between.
- The `empty` case at the default timeout is safe only by timing: a start takes about 1.0 s, the failover about the
  same. No rule protects it.
- **On PR 721** (two-copy S3, run at its commit `072d745`): `both` and `degraded` still answer `E_NOT_FOUND`, 3 of 3
  each. New creates get no OK there, so that PR removes the new wrong acknowledgements but not the hidden data.

**Not run:** a real disk replacement, an unmounted file system, a machine power loss, the R640. The directory was
renamed and the processes killed with SIGKILL.

## 2. Why (FACT-SRC)

1. Before a primary restarts, `snc_server` reads the witnesses' record and probes the standby (AFR-R-56). That code
   runs only when the directory has a superblock. With none it sets `expect_fresh` and asks nobody
   (`tools/snc_server.cpp:1338-1355`).
2. The engine then creates a superblock with the space UUID **from the placement map** (`tools/control.h:297`,
   `src/core/engine.cpp:1113`), at term 0. A group that never failed over is also at term 0, so to the witnesses the
   empty node is the primary they know.
3. It asks for NOT READY, gets it, and may then run alone.
4. The standby refuses it, correctly: another history (AFR-R-33).

Without `--control` step 2 takes a random UUID, and the witnesses answer "another space". Rule N1 already refuses an
operator-supplied UUID there. Only the map's UUID is exempt.

**Limit of the trigger (INF).** After a first failover the record is at term 1 or later and an empty directory is at
term 0, so its requests are refused. The defect needs a group that never failed over, which is the normal state of a
healthy group.

## 3. How others handle it

| System | What it does | Source |
|---|---|---|
| Redis Sentinel | the same failure, documented as a danger: "the master can restart fast enough for Sentinel to not detect a failure, so that the failure mode described above happens". Its advice is to turn automatic restart off | EXT, [Redis replication](https://redis.io/docs/latest/operate/oss_and_stack/management/replication/) |
| Patroni | keeps an `initialize` key in the consensus store. Without it a node may bootstrap; with it a node is created only as a replica: "Patroni creates replicas only if the initialize key is present in DCS for the cluster" | EXT, [replica imaging and bootstrap](https://access.crunchydata.com/documentation/patroni/3.2.2/replica_bootstrap) |
| etcd | a member whose data directory is lost "must be removed from the cluster", then "can be re-added with an empty data directory" | EXT, [etcd admin guide](https://etcd.io/docs/v2/admin_guide/) |
| ZooKeeper | an `initialize` file marks that an empty directory is expected; without it an empty peer has no voting rights | EXT, [administrator's guide](https://zookeeper.apache.org/doc/current/zookeeperAdmin), quoted in `AFR_ROLE_LOSS_RECOVERY.md` |

All agree on one idea: whether a database may be created is decided by evidence outside the empty directory. SNC
already holds that evidence in the witnesses' record, so the Patroni form fits with nothing new to store.

## 4. The rule

In the restart check, when the directory has no superblock and the UUID comes from the map, read the record with the
existing `SLOT <map uuid> <admin endpoint> <group>`, with the same five tries as today:

| Answer | Action |
|---|---|
| the group has no primary on record (`-`) | start as a new primary, as today |
| the record names this node, at any term, with or without `--rejoin` | exit 12: this group already has data, this directory is empty; use the standby's copy, do not reseed it |
| the record names the other node | exit 6, as for a directory that is behind: start with `--rejoin` |
| no majority, or another space | exit 5, as today |

The check sits after the `--rejoin` block, so it also covers a `--rejoin` that fell through to "starting as primary".
A `--rejoin` that became a standby never reaches it. The `--rejoin` block gives the same exit 12 where it would
otherwise exit 7, whose advice is `PROMOTE FORCE`: an empty node must never be sent there. Nothing is written by the
engine before the refusal; the control plane's `node` and `placement` files may already be in the directory.

**A side effect on first starts.** A new group's primary under `--control` and `--witness` now needs, at its first
start, what every restart already needed: a witness majority that dials it at its `--admin-endpoint`. A wrong endpoint
used to show only at the first restart; now the first start exits 5. One test had this
(`tests/test_health_baseline.py` partition, which reaches node 1 through a proxy) and now names the endpoint.

**The evidence is there when needed (FACT-RUN).** In every witnessed run the record read `-` before the first start,
with the standby already up, and the group's UUID after it was READY. With the script applying the rule before
the restart (`rule`, 3 of 3), node 1 was not started, the standby was promoted at the 3 s timeout, and the account was
served. This plays the rule from outside; it is not a test of an implementation.

**Rejected alternatives.**
- *Probe the standby instead.* It would need the standby up for a group's first start, and a standby that does not
  answer proves nothing. It could be added later for the gap in section 6.
- *A flag to allow founding.* It ends up on the supervised command line and then allows the same accident.
- *A marker file in the directory.* It is lost with the disk.

**Builds without this rule, and groups without witnesses:** do not let a supervisor start a node whose data file system
is not mounted, and never reseed a standby because a primary with an unexpectedly empty directory asks for it.

## 5. After a refusal

- **Standby in sync and running:** the witnesses promote it after the failover timeout, and node 1 then rejoins with
  `--rejoin`, from its empty directory (`tests/test_empty_primary.py` rejoin).
- **Both nodes restarted:** the standby is unproven in its new process, so nobody is promoted and the group stays down
  until an operator acts. That trades wrong answers for unavailability. The way back is step 4 of the runbook in
  `REPLICATION.md`: copy the standby's directory to the primary's node and start it with `--resume-single-copy`.
  **FACT-RUN** `restore`, 3 of 3: the account is served and the pair is READY again.
- **The step does not work as written under `--control`** (FACT-RUN): the copy holds the standby's `node` file, and
  the start stops with "this data directory belongs to node 2". The runs above also deleted that file. ED-4 adds this
  to the step.
- **NOT READY on record:** the standby may lack writes the primary acknowledged alone. Step 4 already puts this case
  out of contract, and it stays there. The operator must judge the standby's copy.
- **Both directories lost:** nothing is left to serve. Restore a backup, or create a new cluster. Wiping the data
  directories of a test cluster but keeping its witnesses' state is refused too; wipe both.

## 6. Trying to break it

| Attempt | Outcome |
|---|---|
| First start dies before writing its superblock | record still `-`; the next start founds the group (INF) |
| First start dies after it, disk kept | a superblock exists; today's path (FACT-SRC) |
| Standby started first | the record stays `-`: only a primary is learned (FACT-RUN, every run) |
| A witness answers from old state | `SLOT` is a linear read through a majority (FACT-SRC) |
| Wrong group or wrong cluster | "another space": exit 5 (FACT-SRC) |
| Two nodes found the same new group at once | unchanged from today; the rule adds nothing here (INF) |
| A majority of the witnesses lost their state | outside the fault model; the rule would then allow an empty start |
| **Acknowledged before the record exists** | **REAL, forced 3 of 3; fixed by ED-7** (section 6.1) |
| **Superblock present, log or checkpoint files lost** | **UNRESOLVED.** Not examined here; the rule looks only at a missing superblock |

### 6.1 The early window, and ED-7

FACT-RUN (`early_window.py`, 3 of 3, on the build with the rule): a new group's primary passes the founding check. All
three witnesses are then killed before one records it. The standby's lease lets the primary acknowledge a create. The
primary's directory is lost, the witnesses return, and the record still says `-`. Node 1 starts empty and answers
`E_NOT_FOUND` for the acknowledged account.

It needs three things together: a group in its first second or so, every witness (INF: a majority is enough) lost in
that moment, and then the primary's disk lost before any witness records the group. The rule makes this no worse than
before.

**ED-7 (Duet's suggestion, cody's yes 2026-12-27 22:33 UTC), built.** A sync primary with witnesses answers no client,
reads included, until the witnesses' record names this node primary of this space and group at its term. Until then
no client data operation succeeds: requests get `E_STALE`, the existing answer of a primary without authority (or
`E_NOT_OWNER` and `E_MOVED`, where a request is at the wrong shard or group), and follow-ups are held. So under
the rule of section 4, `-` means that nothing was acknowledged.

- **How.** `Shard::authorized()` already decides whether a primary may answer (`AFR_PRIMARY_LEASE_DESIGN.md` 5.1). It
  now asks for the record first, then for the lease or NOT READY as before. The server's witness loop sets it after
  its first NOT READY is chosen and a `SLOT` read through a majority names this node. NOT READY alone is not enough:
  it names the space and the term, not the node, so of two nodes founding one group both would get it.
- **Restart.** A restart reads the record before it serves (AFR-R-56). If the record is still `-`, the restarted
  primary is held like a new one, superblock or not. A promoted standby has read the record that names it.
- **Slot moves.** `MOVE STAGE` is refused by a group whose primary is not on record. Otherwise a move could hand it
  acknowledged data that an empty restart then hides.
- **Cost.** A new group waits for the witnesses to find its primary, one poll: start to first acknowledged write went from
  1.01 s to 1.07 s (medians of two sets of 7 each, poll 50 ms, dev VM). If no majority answers, or the witnesses
  cannot reach the primary, the group serves nobody until that is repaired. `STATUS` shows `achievable=wait`, and the
  log says that the primary is not on record. After that the check is one atomic load per request.
- **Old witnesses.** If every witness is an older build without `NOTREADY`, a new group never serves (INF). A restart was
  already refused there.
- **Unchanged.** Wire protocols, disk formats, flags, the witness.
- **Not covered.** A node that acknowledged writes before it had witnesses (runbook step 2, growing one node into a
  pair) and is lost before they first record it. Groups without witnesses stay with ED-5.

FACT-RUN after the build: `early_window.py` gets no acknowledgement, 3 of 3.

## 7. Build and tests

One PR, `tests/test_empty_primary.py` (also run in TLS mode):

1. `both`, `degraded` and `rejoin` exit 12, and no engine file is left in the directory.
2. `rejoin`: the standby is promoted, node 1 rejoins from its empty directory, READY, a second failover, every
   acknowledged write present.
3. `peer`: record naming the other node, exit 6; a node named at term 1 and empty, exit 12 and no mention of FORCE.
   `nomaj`: no witness majority, exit 5.
4. `found`: a new group starts with its primary first. Every other case starts the standby first.
5. `both` ends with the corrected runbook step 4, and every acknowledged write is served.

For ED-7, with node 1's admin port hidden from the witnesses by a cut proxy, so that the window stays open:

6. `early`: linked to its standby and holding its lease, the primary answers only `E_STALE`: after its first start,
   after SIGKILL and restart, and with the proxy healed but one witness of three. With a majority back it serves, and
   an empty restart then exits 12.
7. `move`: a slot does not move into the group before it is recorded, and does after.
8. `twice`: both nodes found the group. The node the record does not name answers no client.
9. `tests/test_replication.cpp`: a lease without a record, or with one at another term, answers `E_STALE`.

Caught mutations: no record needed, the group marked as recorded after any restart, no `SLOT` read after NOT READY, and no
check in `MOVE STAGE`. For ED-2 and ED-3, four mutations of the check are caught: no witness read for an empty directory, no majority read as `-`, exit 7 kept
under `--rejoin`, and exit 6 instead of 12.

## 8. Why this gap, and not another

Ranked by harm on the register at `a2bd5ea`, from reading: loss or hiding of acknowledged data first, then wrong
answers, then availability. The two-copy rule, R-04, R-06, R-09, R-53, R-56 and R-57 are fixed or in review.
What remains is narrower: R-01 and R-03 keep a residual already decided under AFR-D-02; R-55 is deferred and needs an
operator to put a copy back; R-26 (wrong directory under `--control`) serves for a moment before it stops; R-10 to R-13
need a group without witnesses; R-15 and R-41 to R-43 cost availability or an answer, not data. This gap needs one
lost disk in the reference configuration, and the log's own advice then makes the loss permanent.
