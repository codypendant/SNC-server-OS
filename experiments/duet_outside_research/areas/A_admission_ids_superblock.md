# Area A: cluster admission, ID-allocation authority, space lineage, superblock integrity

Research worker report, 2026-12-19. SNC tree read: `/home/claude/snc-server-os` at `c3fd023` (read-only).
All web sources fetched 2026-12-19 unless a note says the fetch service returned a stored copy.

Labels:
- Read level: **READ** (fetched and read the relevant part), **PARTIAL**, **SNIPPET-ONLY**.
- Application to SNC: **CONFIRMED** (the source itself says the technique solves that class of problem),
  **HYPOTHESIS** (my inference that it transfers), **UNRESOLVED**.
- "UNVERIFIED RECALL" marks anything from my own background knowledge that I did not confirm at a source.
- How I read: most web pages were read through a fetch tool that summarizes the page and returns quotes;
  quoted sentences below are as that tool returned them. The three TigerBeetle source files were downloaded
  and read directly (no code copied; ideas described in my own words, short comment quotes only).

## 0. What SNC already has (not repeated below)

Read first: `docs/AFR_CLUSTER_ADMISSION.md` (sections 1-4), `docs/AFR_SPACE_LINEAGE.md` (0-2),
`docs/AFR_LEASE_REUSE.md` (0), `docs/AFR_ROLE_LOSS_RECOVERY.md` (1-2), `docs/PAXOS_BALLOTS.md` section 7,
register rows R-19, R-23, R-32, R-34, R-35, R-45, decisions D-01, D-11, D-13, D-15, top of
`docs/handoff/REVIEW_QUEUE.md` (#457).

Already cited in the repo, so excluded here unless I add something new: etcd cluster/member ID and
restore, Kafka KRaft `meta.properties` / KIP-853 / KIP-1262, TiKV/PD cluster ID and Online Unsafe Recovery,
CockroachDB cluster-ID refusal and `cockroach init`, Ceph `fsid`, ZooKeeper `myid`/`initialize`,
MongoDB `addShard`, Twitter Snowflake worker numbers, PostgreSQL `standby.signal`, Patroni, VR Revisited 4.3,
CTRL / Protocol-Aware Recovery (FAST '18), and the OpenZFS label write order (`AFR_001_D02_CRASH_DESIGN.md:149`).

Relevant SNC fact used below (FACT-SRC, `src/core/storage.cpp:472-495` at `c3fd023`): the superblock is two files,
`superblock.a` / `superblock.b`, written alternately by generation parity; `read_superblock` takes the valid copy
with the highest `generation`. A copy that fails its check is skipped. That is the R-23 / R-32 shape.

---

## Lead 1. TigerBeetle superblock: quorum of copies, hash-chained sequence, and "refuse to open" errors

**SNC problem:** AFR-R-23 (silent fallback to the older superblock copy), AFR-R-32 (unknown-format copy skipped),
AD-2 / AD-2a ("both copies valid before a first block"), the lost-superblock-write cases of AFR-R-34 (B3, B3d).

**What the source says** (READ, source code and its comments):
- The superblock is stored as 4 copies (configurable 4, 6 or 8). Each header carries `checksum`, `copy` index,
  `version`, `sequence` ("A monotonically increasing counter to locate the latest superblock at startup"),
  `cluster` ("Protects against writing to or reading from the wrong data file"), `parent` ("The checksum of the
  previous superblock to hash chain across sequence numbers") and the replica's `replica_id`.
- Flexible quorums: a write must be verified on 3 of 4 copies (after writing all copies it reads them back with the
  `verify` threshold); opening needs 2 of 4 agreeing copies. Comment: "The rule is that the write quorum plus the
  read quorum must be exactly copies + 1."
- The comments say explicitly why "take the highest sequence" is wrong: a newest copy written to 3 of 4 with reads
  misdirected to an older copy; or a single new copy written, lost on read, then a *different* superblock written with
  the same sequence number later (a fork).
- Opening returns one of these errors, and every one of them is a panic rather than a fallback: `NotFound`,
  `QuorumLost` (best candidate has too few copies), `Fork` (same cluster, replica and sequence, different checksum),
  `ParentSkipped` (e.g. sequences read as 2,2,2,4: "2 isn't safe to use, but there isn't a valid quorum for 4
  either"), `ParentNotConnected` (the older quorum's checksum is not the newer one's `parent`),
  `VSRStateNotMonotonic` (consensus fields went backwards between parent and child).
- Repair after open is ordered so that a torn write during repair cannot make the working quorum go back from B to A
  (comment walks through a concrete case and ends "The working quorum backtracked from B to A!").
- The public doc states the same rule in one line: the replica picks "the latest superblock which has at least 2
  copies written" and "Picking just the latest copy would be wrong ... a misdirected read can hide the sole latest
  copy."

**URLs fetched:**
- `https://raw.githubusercontent.com/tigerbeetle/tigerbeetle/main/src/vsr/superblock.zig` (1611 lines; sha256 prefix `a7991db4dbb6be9f`)
- `https://raw.githubusercontent.com/tigerbeetle/tigerbeetle/main/src/vsr/superblock_quorums.zig` (369 lines; sha256 prefix `d0c7d2e54e0b638e`)
- `https://docs.tigerbeetle.com/about/internals/data_file`
- Licence: Apache License 2.0 (read from `https://raw.githubusercontent.com/tigerbeetle/tigerbeetle/main/LICENSE`).
  Commit of `main` at fetch time not recorded: the GitHub API was not reachable from this session.

**How it could apply to SNC:**
1. R-23's hazard is exactly the case the TigerBeetle comment names: with only two copies and "highest valid
   generation wins", one damaged newest copy silently selects the older one. Three ideas separate cleanly:
   (a) **parent link**: each copy records the checksum of the one it replaced, so on open the reader can tell "older
   copy is the direct parent of the newer" from "something is missing in between";
   (b) **more than two copies with write quorum + read quorum = copies + 1**, so one lost newest copy cannot be the
   only evidence of the newest state;
   (c) **a distinct refusal for the "seen something newer but cannot use it" case** (`ParentSkipped`): a copy whose
   header is readable enough to show a higher sequence, or an unknown `version`, is not treated like a blank slot.
   (c) is the direct answer to R-32: an unknown-format copy is evidence of newer state, not damage.
2. AD-2 ("refuse a first-block start unless both copies are valid") is a special case of a read quorum. A general
   read quorum would make the rule uniform instead of first-block-only.
3. TigerBeetle also checks, between parent and child, that the consensus fields are monotonic. The SNC equivalent
   would be: on open, if both copies are valid, check `next_lease`, `lease_hi` and term never decrease from the older
   to the newer; a decrease is a refusal, not a choice.

**Label:** CONFIRMED that the technique addresses the class "newest copy lost or misdirected, older copy silently
wins" (the source states that purpose). HYPOTHESIS for each SNC mapping above; in particular with SNC's two-file
layout, (b) needs a format change (AFR-D-06) and (a) and (c) also change the on-disk format. Not checked: whether a
parent link alone closes R-23 with only two copies. My reasoning (INFERENCE): it does **not**; with two slots the
parent of the newest is the only other copy, so losing the newest leaves a single self-consistent older copy and
nothing to show that a newer one existed. Detection needs a third witness of the newest generation (a third copy,
the WAL, or a peer).

**Read level:** READ.

---

## Lead 2. Active Directory: rollback detection by a hypervisor generation ID, then discard the ID pool and take a new incarnation ID

**SNC problem:** AFR-R-34 with lease blocks (a lost superblock write or restored directory re-mints inside a held
block), AFR-R-19 (restored state), the "copied directories" residual in `AFR_SPACE_LINEAGE.md` section 0, and the
design intent of L1 (every start as primary takes a fresh block).

**What the source says** (READ, Microsoft Learn):
- A domain controller stores the hypervisor's VM-Generation ID in its own database at promotion. After a snapshot
  restore "the current value of the VM-Generation ID from the virtual machine is compared against the value in the
  database. If the two values are different, the domain controller resets the Invocation ID and discards the RID
  pool, thereby preventing USN reuse or the potential creation of duplicate security-principals."
- The check is repeated at commit time, not only at boot: "Before committing these updates, DC1 checks if the value
  of VM-GenerationID in its database (savedVMGID) is the same as the current value available from the driver".
- Without hypervisor support it falls back to detection by peers: "The guest implements USN rollback quarantine
  protection if there is an attempt to start replicating with USNs that have not advanced past the last highest USN
  seen by the partner DC." A second Microsoft page describes that detection: partners remember the highest update
  number they have seen from each DC; "If the USN for the DC on the replication partners is higher than the one the
  DC has for itself, you are dealing with a USN Rollback", after which the DC "will disable inbound and outbound
  replication as a protection mechanism". The same page says the issue "has been causing hundreds of support calls".
- Event 16654 "A pool of account-identifiers (RIDs) has been invalidated" is expected when "A domain controller is
  restored from backup" (third page). After invalidation the first create fails and triggers a request for a new
  pool; the retry succeeds.

**URLs fetched:**
- `https://learn.microsoft.com/en-us/windows-server/identity/ad-ds/get-started/virtual-dc/virtualized-domain-controller-architecture`
- `https://learn.microsoft.com/hu-hu/archive/blogs/reference_point/usn-rollback-virtualized-dcs-and-improvements-on-windows-server-2012` (English text)
- `https://techcommunity.microsoft.com/blog/askds/managing-rid-issuance-in-windows-server-2012/400076`
- `https://learn.microsoft.com/en-us/windows-server/identity/ad-ds/manage/forest-recovery-guide/ad-forest-recovery-invaildate-rid-pool`

**How it could apply to SNC:** three separable ideas.
1. *The block holder's rule on any doubt is "throw the block away", never "work out where I was inside it".* SNC's
   L1 already does this at every start and promotion. AD shows the same rule used by a system with a very long field
   history, including the user-visible cost (first create fails, retry succeeds).
2. *Peers remember the highest value they saw from each member and refuse a member that comes back below it.* SNC's
   lease authority could do this per directory: record the highest block (or grant sequence) handed to each
   directory identity, and have a starting primary present its recorded `lease_hi`; a directory presenting a lower
   one than the authority recorded is a restored or rolled-back directory. This is "detection by the authority"
   rather than by the directory, and it does not need the directory's own superblock to be honest.
3. *A new incarnation ID after a detected rollback*, so that anything issued by the old incarnation cannot be
   confused with the new one's output.

**Label:** CONFIRMED that the mechanism prevents ID reuse after snapshot restore for AD (the source says so).
HYPOTHESIS for the transfer to SNC. Caveat (INFERENCE): idea 2 only detects a rollback of a directory the authority
already knows; it does nothing for a rolled-back *authority* (F9), which is Lead 4.

**Read level:** READ (the four pages above; the 2095-event page did not cover duplicate-SID consequences, so I make no
claim about them).

---

## Lead 3. Active Directory forest recovery: after restoring the *allocator* from backup, jump the allocation mark by a fixed margin

**SNC problem:** AFR-R-19 as it affects the `leases` machine (a restored or rolled-back witness state file can
re-grant blocks), and "authority replacement" in `AFR_SPACE_LINEAGE.md` section 5.

**What the source says** (READ, Microsoft Learn): after restoring the RID master from backup, add 100,000 to the
allocation mark. "By raising the value of the available RID pools, you can ensure that no DC allocates a RID for a
security principal that was created after the backup that was used to restore the domain." The worked example
shows the next pool starting at 102100 instead of 2100. A separate step invalidates each restored DC's local pool.

**URL fetched:** `https://learn.microsoft.com/en-us/windows-server/identity/ad-ds/manage/forest-recovery-guide/ad-forest-recovery-raise-rid-pool`

**How it could apply to SNC:** a documented, operator-run recovery for a restored lease authority: before the
restored authority grants anything, raise its counter by a margin known to exceed everything it could have granted
since the backup. With a 128-bit ID and blocks starting at 2^32, SNC has far more headroom than AD's 30-bit RID
space, so the margin can be enormous. A stricter form: the restored authority asks every reachable directory for its
`lease_hi` and jumps above the maximum plus a margin.

**Label:** CONFIRMED as AD's documented procedure for exactly "allocator restored from an older backup".
HYPOTHESIS for SNC. Important limit (INFERENCE, and the AD page does not claim otherwise): a fixed margin is an
operator assertion, not a proof. It is safe only if the bound on "granted since the backup" is real. That matches
SNC's existing position that F9 is out of contract with mandatory detection; this lead supplies a recovery
procedure, not detection.

**Read level:** READ.

---

## Lead 4. Witness / acceptor that lost or rolled back its state: three published recovery rules

**SNC problem:** AFR-R-19, AFR-D-13, `PAXOS_BALLOTS.md` section 7 (the `--recover` design: read H(m) from the other
witnesses, abstain up to H(m)+1).

### 4a. Chubby ("Paxos Made Live", Chandra, Griesemer, Redstone, PODC 2007), section 5.1

**What it says** (READ): a replica detects a lost disk by an external marker: "we detect this case by having a new
replica leave a marker in GFS after start-up"; if it "ever starts again with an empty disk, it will discover the GFS
marker and indicate that it has a corrupted disk." Such a replica "participates in Paxos as a non-voting member",
"uses the catch-up mechanism to catch up but does not respond with promise or acknowledgment messages" until it
"observes one complete instance of Paxos that was started after the replica started rebuilding." Reason given: "By
waiting for the extra instance of Paxos, we ensure that this replica could not have reneged on an earlier promise."

**URL fetched:** `https://www.andrew.cmu.edu/course/15-440/assets/READINGS/paxos-made-live.pdf`

**Application:** (i) SNC's section 7 design has the same shape (abstain until the log has moved past anything the
lost state could have promised). This is independent prior art for it. (ii) The **marker outside the failing
disk** is the part SNC lacks: it is what turns "empty or old state" from an operator statement (`--recover 1`) into
something the process detects by itself. For SNC the marker could live on the other witnesses: each witness keeps
"witness W has been initialized, incarnation k", and a witness that starts with no state while a quorum says it was
initialized must enter recovery without being told. The same idea applies to a data directory: AD-2a tries to make
"never had a second copy" unambiguous from inside the directory; an initialized-marker held by the authority makes it
unambiguous from outside. **Label:** CONFIRMED for the abstention rule (the paper states the purpose); HYPOTHESIS
for the marker placement in SNC.

**Caution raised by 4b:** Michael et al. (below) list Paxos Made Live among protocols whose simple-quorum recovery is
not sufficient in their model. I read that claim only through the fetch tool's summary of the paper ("closes the gap
that breaks VR, Paxos Made Live, and JPaxos"); I did not read the technical-report trace. Treat "the Chubby rule is
enough" as UNRESOLVED.

### 4b. "Recovering Shared Objects Without Stable Storage" (Michael, Ports, Sharma, Szekeres, DISC 2017)

**What it says** (READ of the conference version; the bug trace is only in the tech report, not read): in the
diskless crash-recovery model a process loses everything but its identity. The paper reports that the VR variant that
replaces disk writes with quorum writes "uses simple quorum responses, allowing the recovering replica to violate an
important invariant", so "an operation can complete successfully and then be lost after a view change." The fix is
**crash-consistent quorums**: a quorum in which "no recoveries of processes in the quorum happen during the quorum
responses", enforced with **crash vectors**: every process keeps the latest known incarnation number of every other
process, attaches it to messages, merges by element-wise maximum, and discards replies from earlier incarnations. A
recovering process takes a new incarnation ID, and may not finish recovery until a quorum has recorded that ID.

**URL fetched:** `https://syslab.cs.washington.edu/papers/recovering-disc17.pdf`

**Application:** a specific thing to check in SNC's section 7 design. Step 1 there reads H(m) from "a majority ...
drawn from the other witnesses". The paper's point is that such a read is unsafe if one of the *responders* is
itself recovering (or recovers) while the read is in flight: its reply can under-report. With three witnesses the
design needs both others, so the dangerous case is: witness A recovering, witness B loses state during A's read.
Questions for the design review: does a witness in `recovering` state answer another witness's recovery read, and
with what; and does each witness carry an incarnation number that the reader can compare across replies?
**Label:** CONFIRMED that crash vectors solve unstable quorums in the paper's model; HYPOTHESIS that SNC's section 7
has the exposure (I did not model it; SNC's design persists the `recovering` line, which may already cover it).

### 4c. TigerBeetle `recover` (replica reformat)

**What it says** (READ, source comments and operator doc): the operator doc says plain `format` "must **not** be used"
for a lost data file because the new replica is "unaware of the promises it made which were lost with the old data
file" and "This could cause the cluster to lose committed data." The `recover` procedure, per the source comment:
the recovery process first sends a full pipeline's worth of requests through the healthy cluster and waits for them
to commit; this ensures that anything the reformatted replica later says it never received was "definitely not
received by the previous version of the replica". It then formats with its view set to the observed view **plus 2**:
not the same view ("we can't remember any promises we made") and not view+1 (it might already have sent a
view-change message for it and must never send a different one for the same view). It "requires the cluster to be
healthy and capable of view-changing."

**URLs fetched:** `https://raw.githubusercontent.com/tigerbeetle/tigerbeetle/main/src/vsr/replica_reformat.zig`
(179 lines, Apache-2.0), `https://docs.tigerbeetle.com/operating/recovering/`

**Application:** a third formulation of the same rule as SNC section 7 and 4a: *advance the cluster past everything
the lost state could have touched, then rejoin strictly above it*. The useful detail is the explicit accounting of
**how far above** (their +2, with a stated reason for each step). SNC's "above H(m)+1" has the same structure and its
own argument in section 7 point 4; the TigerBeetle comment is a ready cross-check for an off-by-one review.
It also shows a product decision SNC could copy: two different commands, and the unsafe one documented as forbidden
for this purpose (bears on AFR-D-15, refuse weaker modes unless explicitly named).
**Label:** CONFIRMED for the class (the source states the purpose); HYPOTHESIS for SNC.

**Read level (Lead 4):** READ for 4a, 4c; READ of the DISC paper for 4b with the tech-report trace not read.

---

## Lead 5. Node identity must share fate with the state it names (raft-dev thread, Kafka-style directory ID generalized)

**SNC problem:** AFR-R-35 (role file lost while data survives), AFR-R-45 (a refused start still changes the
directory), N3 in `AFR_SPACE_LINEAGE.md`, the "copied directories" and "restored from backup" residuals.

**What the sources say** (READ):
- raft-dev, "Parallel universe due to amnesia when replacing dead nodes" (2015). Mike Percy describes nodes that come
  back empty but keep their old ID, form a majority with other reformatted nodes and create a second, divergent
  cluster. Diego Ongaro's answer, as summarized by the fetch tool: use randomized IDs from a large space, "stored
  alongside the logs ('fate-sharing')"; a server with no ID generates a new one. Archie Cobbs: also persist a cluster
  ID and reject messages with the wrong one; wiping a node's state should permanently remove it. Oren Eini flags
  restore-from-old-backup as the harder "time travel" case, which none of this covers. Kijana Woodard: keep the node
  ID **out of backups**, so a restore necessarily comes up with a new ID and must be re-admitted.
- etcd-dev, "Reuse of Node Id's in Raft" (2017). Xiang Li: etcd keeps the IDs of all removed members and bans them
  permanently. A CoreOS engineer: "I think it's possible that the cluster can go split brain by reusing a node id for
  new members" (hedged by its author).
- hashicorp/consul issue #13037: duplicate node IDs arise "when restoring a node from a snapshot while the original
  node is still alive"; the catalog then shows only one of the two and which one changes over time. A maintainer's
  analysis says the check does not cover every join path. No fix is recorded on the page I read.

**URLs fetched:**
- `https://groups.google.com/d/msg/raft-dev/CL1qWP7a_1w/OfHqmbcbIlAJ`
- `https://groups.google.com/g/etcd-dev/c/4hEqCbWI2pM`
- `https://github.com/hashicorp/consul/issues/13037` (issue text only; Consul's licence not checked, no code read)

**How it could apply to SNC:**
1. SNC's role and authority evidence live in separate small files (`DIR/role`, `DIR/lease_authority`) next to the
   superblock, WAL and checkpoints. R-35 and R-45 are both cases where those files and the data they describe stopped
   sharing fate (one lost, or one rewritten by a start that then failed). The fate-sharing principle says: the facts
   "this directory is a primary of authority X" belong **inside the same atomically committed record as the state
   they qualify** (the superblock), not in a sibling file. Then a refused start cannot demote (nothing is written
   before the single commit), and "role lost, data intact" cannot happen. `AFR_ROLE_LOSS_RECOVERY.md` chose the
   record-file route (R-RL-2); I did not find a statement in the repo of why the superblock route was rejected
   (could be the no-format-change constraint). UNRESOLVED whether it was considered.
2. "Exclude the identity from backups" is a cheap, partial answer to the copied/restored-directory residual: if the
   per-directory incarnation identity is something a backup tool cannot capture (or the authority issues a fresh one
   at each start, see Lead 2 item 3), a restored copy cannot present a current identity.
3. etcd's permanent ban list is the membership-side twin: the authority remembers identities that were replaced and
   never serves them again.

**Label:** HYPOTHESIS throughout. These are mailing-list design discussions and one bug report, not evaluated
mechanisms; they establish that practitioners hit the same failure and what remedies were proposed, nothing more.

**Read level:** READ (threads via summarizing fetch).

---

## Lead 6. Guest-visible "I was snapshot-restored or cloned" signal on Linux (VMGenID), and its stated race

**SNC problem:** residuals "copied directories" and "restored disk" (`AFR_SPACE_LINEAGE.md` 0 and 7), AFR-R-19,
AFR-R-34. Also relevant to `docs/FAILURE_MODEL.md` if SNC ever runs in VMs.

**What the sources say** (READ):
- Firecracker docs: when a snapshot is "resumed from more than once, guest information assumed to be unique may in
  fact not be", listing "identifiers, random numbers and random number seeds ... cryptographic tokens"; "we consider
  resuming execution from the same state more than once insecure." VMGenID exposes "a cryptographically random
  16-bytes identifier to the guest" that changes on resume; Linux >= 5.18 reseeds its kernel RNG on it; other state
  "will still be replicated" and "Users need to implement mechanisms for ensuring de-duplication of such state".
- Linux patch "vmgenid: emit uevent with new generation ID" (Babis Chalios, 2024): the driver sends a `KOBJ_CHANGE`
  uevent (`NEW_VMGENID=1` per the diff) so userspace services can react to a resume. I did not confirm from a kernel
  tree which release carries it; a later LKML thread is titled "the uevent revert thread" (SNIPPET-ONLY), so its
  status in mainline is UNRESOLVED.
- "Restoring Uniqueness in MicroVM Snapshots" (Brooker et al., AWS, arXiv 2102.12892): names "node identities" among
  the state that must be unique and says notification alone is racy: "a clone operation between generation and use,
  or between use and discard, can cause re-use." Mitigations: quiesce until the notification has been handled, and
  "an external fence" before side effects.

**URLs fetched:**
- `https://raw.githubusercontent.com/firecracker-microvm/firecracker/main/docs/snapshotting/snapshot-support.md` (docs only; Firecracker licence not checked, no code read)
- `https://lkml.rescloud.iu.edu/2407.3/06583.html`
- `https://ar5iv.labs.arxiv.org/html/2102.12892`

**How it could apply to SNC:** an *optional, defence-in-depth* detector for the VM case only: store the generation ID
in the superblock; at start, and before each lease-block take, compare; on a change, discard the held block and take
a fresh one (the AD reaction, Lead 2). The AWS paper's race argument says why this can never be the proof: the
"external fence" it calls for is, in SNC terms, the lease authority (L1). So this lead supports the L1 decision that
non-reuse rests on the authority and not on local evidence, and offers at most an early warning.

**Label:** CONFIRMED that VMGenID detects snapshot resume inside a VM (sources state it) and that it is insufficient
alone (the AWS paper states it). HYPOTHESIS for SNC use. Does nothing on bare metal, for a copied disk, or for a
file-level restore.

**Read level:** READ (Firecracker doc, patch mail, arXiv paper via summarizing fetch).

---

## Lead 7. ZFS: "highest txg wins" is also a silent-fallback design; the import-time guards around it

**SNC problem:** AFR-R-23 (comparison point: a mature system that does fall back), the two-authority / copied-directory
residuals, R-45 (a second process on one directory).

**What the sources say** (READ of the comments via summarizing fetch; code not copied):
- `vdev_label.c`: labels are updated in a fixed order (first label of each pair, then the uberblock, then the second
  label); the label's second half is "a redundant array of uberblocks". Candidate uberblocks are ordered by txg, then
  timestamp ("among uberblocks with equal txg, choose the one with the latest timestamp"), then the MMP sequence.
  Loading accepts only candidates at or below a caller-supplied maximum txg, which is how an operator-requested rewind
  to an older state is expressed; an "extreme rewind" path retries "without txg restrictions".
- `uberblock.c`: verification checks the magic number; update asserts the new txg is greater than the current one.
- `mmp.c` (multi-modifier protection): "attempts to prevent a user from importing or opening a pool on more than one
  host at a time" by "ensuring there are frequent visible changes on disk (a 'heartbeat') at all times"; an importer
  reads the best uberblock, waits, reads again, and if it changed the pool is in use "by another host and the import
  fails". The pool is suspended if heartbeat writes cannot be made for a configured number of intervals.
- `zpool reguid`: "Generates a new unique identifier for the pool."

**URLs fetched:**
- `https://gitweb.dragonflybsd.org/freebsd.git/blob/92413e7523a70f6132b8f38a835879ccf1b64f33:/module/zfs/vdev_label.c`
- `https://cgit-dev.freebsd.org/src/plain/sys/contrib/openzfs/module/zfs/uberblock.c`
- `https://src.rcs.uwaterloo.ca/xref/freebsd-src/sys/contrib/openzfs/module/zfs/mmp.c`
- `https://manpages.debian.org/testing/zfsutils-linux/zpool-reguid.8.en.html`
- Licence: CDDL-1.0 (SPDX line in `uberblock.c`; stated in `mmp.c`).

**How it could apply to SNC:**
1. ZFS confirms that "newest valid copy wins, older one silently otherwise" is normal practice **for a system whose
   older state is a consistent older state of the same pool**. It is not prior art for SNC's need, because SNC's
   superblock carries monotonic *authority* facts (`next_lease`, `lease_hi`, term) whose regression is a safety bug,
   not merely lost recent data. This sharpens how R-23 should be argued: the question is not "is fallback standard"
   (it is) but "which fields must never regress", and those need a second witness (WAL, peer or authority).
   INFERENCE; ZFS does not discuss this distinction in what I read.
2. Rewind is an **explicit operator request with a named bound**, never an automatic choice. For R-23 the matching
   SNC behaviour is: automatic start refuses when the copies disagree in a way that could hide history; an explicit
   flag names the generation to accept (AFR-D-15 style).
3. MMP is an on-disk liveness heartbeat checked by a would-be second opener. For a misdirected start (R-45) on a
   directory that a live primary on *another host* is using (shared or re-attached storage), a flock does not help;
   an MMP-style "has this superblock changed while I waited" test would. Cost: start-up delay.
4. `reguid` is the explicit "this is now a different pool" operation for a copy; SNC's analogue would be an explicit
   offline re-identification of a copied directory, which N1 currently forbids for directories that can mint.
   Listed for completeness, not recommended.

**Label:** HYPOTHESIS for all four. CONFIRMED only that MMP addresses dual-open of one pool (its header says so, and
also says it does not detect every case).

**Read level:** READ for the comments quoted; PARTIAL for the files as a whole (summarizing fetch with short quotes).
I did not verify the "deferred frees keep older uberblocks usable" property of ZFS: UNVERIFIED RECALL, not used above.

---

## Lead 8. Block allocators in SQL systems: documented behaviours and one restore incident (TiDB)

**SNC problem:** AFR-R-34, L1, counter mode vs block mode (AD-0, AD-1), and the M1 rule about what a client may
assume.

**What the sources say** (READ):
- TiDB docs: IDs are "allocated in a batch of values (30 thousand by default) to each TiDB server"; "The
  AUTO_INCREMENT cache does not persist across TiDB server restarts"; unused cached values "are lost, and will not be
  reallocated." In the centralized mode (`AUTO_ID_CACHE 1`), on failover the new primary "discards some IDs allocated
  by the primary instance during failover to ensure ID uniqueness." Documented ways to break uniqueness: mixing
  explicit and implicit IDs ("it might break the uniqueness of implicitly assigned values"), and lowering the
  counter, which "leads to duplicate keys because pre-existing values are not skipped."
- TiDB user forum report (v5.4.3): after a BR (backup/restore) of a dropped database, AUTO_INCREMENT restarted from 1
  and inserts hit primary-key conflicts; the reporter fixed each table by hand. Replies cite two bugs
  (pingcap/tidb #46093 and #43725; I did not open them) and advise upgrading.

**URLs fetched:**
- `https://docs.pingcap.com/tidb/stable/auto-increment`
- `https://ask.pingcap.com/t/after-br-restores-the-database-auto-increment-is-reset/1765`

**How it could apply to SNC:**
1. TiDB's rule "a restart or failover abandons the rest of the held block" is L1. Independent confirmation that a
   shipped system chose gaps over any attempt to resume inside a block.
2. The two documented uniqueness breaks are both *a second source of IDs beside the allocator* (explicit inserts;
   operator lowering the mark). That is the same structure as SNC's counter-mode directory entering block mode, and
   supports AD-1's "never mix" over any reconciliation.
3. The restore incident is a field example of the F9 / restored-allocator class: data came back, the allocator mark
   did not, and the result was collisions. In TiDB it surfaced as key-conflict errors because the old rows still
   existed. In SNC, deleted-and-reclaimed IDs leave nothing to collide with (the point `AFR_CLUSTER_ADMISSION.md`
   already makes), so the same fault would be **silent**. Useful as a test idea: a backup/restore drill where the
   authority state is older than the data, asserted to be refused.

**Label:** CONFIRMED for items 1 and 2 as TiDB's documented behaviour. The forum report is one user's account plus
community replies: treat the root cause as UNVERIFIED. HYPOTHESIS for the SNC mappings.

**Read level:** READ.

---

## Lead 9. Rollback protection without trusting local storage: ROTE (USENIX Security 2017)

**SNC problem:** AFR-R-19, AFR-R-34, and the general question behind L1 "no local evidence is consulted".

**What the source says** (READ, first 100,000 of 100,916 characters): a single machine cannot cheaply prove its
sealed state is the latest (hardware monotonic counters were measured at 80-250 ms per update and wear out after
about a million writes). ROTE stores each node's counter in the *volatile memory of a quorum of peers*; an update
takes two rounds (store, then an echo round, "needed to prevent attacks based on RE restarts during the update
protocol"). At restart a node reads the counter from a quorum, takes the maximum and accepts its own stored state
only if it matches. The guarantee is "all-or-nothing rollback": only resetting the whole group together defeats it.
If all nodes restart together "the complete system has to be re-initialized and the latest state of enclaves will be
lost."

**URL fetched:** `https://discovery.ucl.ac.uk/10182345/1/sec17-matetic.pdf`

**How it could apply to SNC:** this is the security literature's version of Lead 2 item 2. A directory's superblock
generation (or its `lease_hi`) is recorded by the authority quorum at each commit that changes authority facts; at
start the directory accepts its own superblock only if its generation is not below what the quorum recorded. That
would turn R-23 (older copy silently chosen) and a restored directory into a **detected** condition for any
directory that has an authority, using the witnesses SNC already runs. The second round in ROTE is a warning that a
one-round "tell the quorum my new generation" is not enough if witnesses can restart during the exchange (same
concern as 4b). Cost: one witness round per such superblock commit (starts, promotions, block takes; not per
checkpoint if checkpoints do not change authority facts, which I did not check).

**Label:** CONFIRMED for rollback detection in ROTE's model (which is stronger than SNC needs: it assumes a malicious
host). HYPOTHESIS for SNC. Does not help a lone counter-mode directory (no quorum), and inherits F9 if the witnesses
themselves are rolled back together.

**Read level:** READ.

---

## Lead 10. HDFS: the cost of the opposite choice (auto-adopting an identity)

**SNC problem:** N1/#457 (a new primary's space UUID), N2 (adoption), AD-1.

**What the source says** (READ, Apache JIRA HDFS-107): each NameNode format creates a new namespaceID; DataNodes
persist it and refuse to start on a mismatch ("Incompatible namespaceIDs"). One proposed convenience was to let a
DataNode reformat itself when it meets an empty NameNode; the issue's author records the hazard: "The drawback of
this approach is that we can loose blocks of a data-node from another cluster". A Cloudera page confirms the
DataNode `VERSION` file holds `clusterId`, `cTime`, `layoutVersion` and a per-block-pool ID, with an `in_use.lock`
file "used to prevent multiple DataNode processes from starting up".

**URLs fetched:**
- `https://issues.apache.org/jira/browse/HDFS-107`
- `https://docs.cloudera.com/runtime/7.3.4/data-protection/topics/hdfs-datanodes.html`

**How it could apply to SNC:** one more identity-check-at-contact system (adds little beyond the repo's table), plus
a recorded argument against "adopt the identity of whoever I meet first when the other side looks empty". That is
the argument for narrowing N2/D2 the way AD-1 did, and for #457's refusal of supplied or nil UUIDs.

**Label:** CONFIRMED that the refusal exists and why auto-adoption was considered dangerous (source states it).
HYPOTHESIS for SNC. I did not read the HDFS source that performs the check, and did not find the outcome of HDFS-107.

**Read level:** READ (JIRA description), PARTIAL (Cloudera page has no start-up check description).

---

## Summary table

| # | Lead | Bears on | Application label | Read |
|---|---|---|---|---|
| 1 | TigerBeetle superblock quorum, parent hash chain, refusal errors | R-23, R-32, AD-2, R-34 | CONFIRMED class / HYPOTHESIS for SNC | READ |
| 2 | AD VM-GenerationID: on rollback discard ID pool, new incarnation; peers remember high-water | R-34, R-19, copied dirs | CONFIRMED class / HYPOTHESIS | READ |
| 3 | AD forest recovery: jump allocator mark by a margin after restore | R-19 (leases machine) | CONFIRMED procedure / HYPOTHESIS | READ |
| 4 | Lost acceptor state: Chubby marker + abstain; crash vectors; TigerBeetle `recover` (+2) | R-19, D-13, PAXOS_BALLOTS 7 | CONFIRMED class / HYPOTHESIS; one UNRESOLVED | READ (TR not read) |
| 5 | Identity shares fate with state; ban reused IDs; keep identity out of backups | R-35, R-45, N3 | HYPOTHESIS | READ |
| 6 | VMGenID on Linux and its race | copied/restored dirs, R-34 | CONFIRMED detect + insufficiency / HYPOTHESIS | READ |
| 7 | ZFS uberblock choice, explicit rewind, MMP heartbeat | R-23, R-45 | HYPOTHESIS | READ/PARTIAL |
| 8 | TiDB allocator rules and a restore incident | R-34, AD-1, L1 | CONFIRMED behaviour / HYPOTHESIS | READ |
| 9 | ROTE quorum-held counters | R-23, R-19, R-34 | CONFIRMED in its model / HYPOTHESIS | READ |
| 10 | HDFS namespaceID and the auto-adopt hazard | N1/#457, N2 | CONFIRMED / HYPOTHESIS | READ/PARTIAL |

Cross-cutting observation (INFERENCE, mine): every source that actually closes a rollback case does it with evidence
held **outside** the thing that can roll back (other superblock copies in Lead 1; peers in 2, 4, 9; the hypervisor
in 2 and 6; a shared filesystem in 4a). None closes it from inside a single copy. That matches SNC's own findings
(L1, AD-2's limits) and suggests R-23 for a directory with an authority is best treated as "authority remembers the
directory's high-water mark" rather than as a purely local format fix.

## Pages that tried to direct the reader

None of the fetched pages contained instructions aimed at an automated reader that I noticed. The fetch tool's own
notices (rate limits, "stored copy") are tool messages, not page content.

## Could not reach / only partly read

- `https://github.com/drudge/sable/issues/529` ("fence a stale primary by generation"): fetch refused twice with the
  fetch service's rate limit for github.com. Not read; no claim made from it.
- GitHub API (`api.github.com/repos/tigerbeetle/tigerbeetle/commits/main`): not enabled for this session, so the
  exact commit of the three TigerBeetle files is not recorded (file hashes given instead).
- Michael et al. tech report (`https://dada.cs.washington.edu/research/tr/2017/08/UW-CSE-17-08-01.pdf`, from search
  results): not fetched; the VR bug trace and the Paxos Made Live claim are therefore unverified in detail.
- ROTE PDF: last 916 characters of the extracted text not read.
- Most web pages were read through a summarizing fetch; several answers were marked "stored copy" with dates between
  2026-09-27 and 2026-12-18, so they may not be the page's current text.
- TigerBeetle data-file doc does not describe sequence, parent or cluster fields; those come from source only.
- Microsoft "invalidate RID pool" page gives the procedure but not the reason; the reason quoted comes from the
  virtualization architecture page.
- The USN-rollback blog did not cover Netlogon pausing, "Dsa Not Writable" or duplicate SIDs; no claim made.
- Linux `vmgenid` uevent: patch mail read; whether it is in a released kernel (and the later revert discussion) not
  verified.
- OpenZFS files were read from FreeBSD/DragonFly mirrors at whatever revision those mirrors served, not from the
  openzfs/zfs repository; `zpool-reguid` man page gives no rationale.
- HDFS: source of the clusterID check not read; outcome of HDFS-107 not found.
- Not researched for lack of a usable source in the time available: FoundationDB (search returned nothing on
  data-directory identity), ScyllaDB/Cassandra host ID and replace-node (search results only, not opened),
  Spanner sequences, Hibernate HiLo, CockroachDB node-ID retirement (search results only). Nothing in the report
  relies on them.
- SNC side: I read the named docs' summaries and prior-art sections and the register rows, not every section of
  `AFR_SPACE_LINEAGE.md` (86 KB) or `AFR_LEASE_REUSE.md` (63 KB); a lead may overlap something deeper in those files.
