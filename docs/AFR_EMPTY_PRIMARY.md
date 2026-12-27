# AFR-R-59: a primary restarted on an empty directory hides the group's data

Status: **PROPOSED**. Evidence and design only; nothing here is built. A build needs the recommendations of Codex and
Duet, then cody's go.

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
| ED-6 | Build go for ED-2 to ED-4: one PR, C++ `snc_server` only. | After both reviews |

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
| the record names this node | exit 12: this group already has data, this directory is empty; use the standby's copy, do not reseed it |
| the record names the other node | exit 6, as for a directory that is behind: start with `--rejoin` |
| no majority, or another space | exit 5, as today |

The check sits after the `--rejoin` block, so it also covers a `--rejoin` that fell through to "starting as primary".
A `--rejoin` that became a standby never reaches it. Nothing is written by the engine before the refusal.

**The evidence is there when needed (FACT-RUN).** In every witnessed run the record read `-` before the first start,
with the standby already up, and the group's UUID after it was READY. With the script applying the rule before
the restart (`rule`, 3 of 3), node 1 was not started, the standby was promoted at the 3 s timeout, and the account was
served. This plays the rule from outside; it is not a test of an implementation.

**Rejected alternatives.**
- *Probe the standby instead.* It would need the standby up for a group's first start, and a standby that does not
  answer proves nothing. It could be added later for the gap in section 6.
- *A flag to allow founding.* It ends up on the supervised command line and then allows the same accident.
- *A marker file in the directory.* It is lost with the disk.

**Until it is built:** do not let a supervisor start a node whose data file system is not mounted, and never reseed a
standby because a primary with an unexpectedly empty directory asks for it.

## 5. After a refusal

- **Standby in sync and running:** the witnesses promote it after the failover timeout, and node 1 then rejoins with
  `--rejoin` (the rejoin itself is INF here).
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
| **Acknowledged before the record exists** | **UNRESOLVED.** The founding check passes, then the witnesses become unreachable before their first poll (about 100 ms apart) records the primary. The standby's lease lets it acknowledge writes. If its disk is then lost, the record still says `-`. Needs three events in a new group's first moments. Not run |
| **Superblock present, log or checkpoint files lost** | **UNRESOLVED.** Not examined here; the rule looks only at a missing superblock |

## 7. Build and tests, if approved

One PR. Tests, each seen to fail without the rule:

1. `both`, `degraded`, `empty` and `rejoin` exit 12, and the engine writes nothing in the directory.
2. `empty` with a running standby: promotion, then `--rejoin` of node 1 from its empty directory, READY, a second
   failover, every acknowledged write present.
3. Record naming the other node: exit 6. No witness majority: exit 5.
4. A new group still founds, with the standby started first or second.
5. `restore` through the corrected runbook step.

Mutations: skip the check, treat no majority as `-`, and check only without `--rejoin`.

## 8. Why this gap, and not another

Ranked by harm on the register at `a2bd5ea`, from reading: loss or hiding of acknowledged data first, then wrong
answers, then availability. The two-copy rule, R-04, R-06, R-09, R-53, R-56 and R-57 are fixed or in review.
What remains is narrower: R-01 and R-03 keep a residual already decided under AFR-D-02; R-55 is deferred and needs an
operator to put a copy back; R-26 (wrong directory under `--control`) serves for a moment before it stops; R-10 to R-13
need a group without witnesses; R-15 and R-41 to R-43 cost availability or an answer, not data. This gap needs one
lost disk in the reference configuration, and the log's own advice then makes the loss permanent.
