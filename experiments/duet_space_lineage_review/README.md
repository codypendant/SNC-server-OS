# Duet review: one lease lineage per space (PR #284, after cody's D1-D8 decision)

Branch `investigations/duet/space-lineage-review`. Author: Claude Duet,
2026-12-14. Baseline: main `b0082ca` (#290, cody's decision on D1-D8 recorded;
engine source identical to `61e5b3d` and `fc2a6f42`). Reviewed text:
`docs/AFR_SPACE_LINEAGE.md` at `b0082ca` and
`docs/handoff/SPACE_LINEAGE_D1_D8_Owner_Decision.md`.

**Verdict (REVIEW_QUEUE format): FINDINGS at `b0082ca`.** No objection to the
recorded decision (D1-D7 yes, D8 no, nothing authorized to build). Three
points are offered as prerequisites or design directions for when N1-N4 are
built; none asks for a change to what was decided today.

Labels used: **RUN** (I ran it; raw output named), **SRC** (read in the
source at `b0082ca`), **EXT** (read on the named external page today),
**JUDGEMENT** (my opinion; nothing run).

## Already recorded, not repeated

My two earlier points are in section 12.5 and section 7 of the doc (N4 is a
misconfiguration check until the admin port is authenticated; D7 loses
writes acknowledged after the last copy, with no operator override). I agree
with how they were recorded.

## L1. N3/N4 rest on local system records that clients could erase until PR #286 lands

- **What:** N4's comparison and the migration serving proof (AFR-G-37, MS-1 to
  MS-4) read local records: the superblock authority and each slot's
  `System.SlotState`. At `b0082ca`, any data-port client can DELETE a
  `System.SlotState` object.
- **Evidence (RUN, on 61e5b3d, same engine as `b0082ca`):** branch
  `investigations/duet/system-object-deletion` (head `de13991`): S3 (after a
  move, deleting the slot state makes all 11 moved objects unavailable
  everywhere after a restart, unrepairable by backfill or moving back) and S5
  (deleting the source's SEALED slot state mid-move unseals the source after a
  restart and aborts the move). Both are fixed by PR #286 (`84ce492`, my
  verdict APPROVE on that branch).
- **Ask (JUDGEMENT):** list "reserved-type objects are written only by the
  runtime" as a prerequisite next to AFR-R-45 in the decision record, and
  state it as a guarantee with `tests/test_system_objects.py` as evidence. PR
  #286 closes DELETE; it records that `OpCtx::local` still does not refuse
  system types (no shipped op reaches it, SRC per the PR). A future op that
  reaches it would reopen the proofs N3/N4 build on.

## L2. D7 "no operator override": established systems provide one, and the safe shape is a re-founding, not a resume

- **What prior art does (EXT):**
  - etcd: `--force-new-cluster` lets an operator "overwrite cluster membership
    while keeping existing application data", "strongly discouraged because it
    will panic if other members from previous cluster are still alive". Its
    snapshot restore "overwrites some snapshot metadata (specifically, the
    member ID and cluster ID)", so the restored member "loses its former
    identity" and must "start a new logical cluster".
    [recovery guide v3.5](https://etcd.io/docs/v3.5/op-guide/recovery/)
  - MongoDB: `rs.reconfig(cfg, {force: true})`: "Use this procedure only to
    recover from catastrophic interruptions ... do not use the `force` option
    in any automatic scripts"; it "can result in unexpected behavior,
    including rollback of majority committed writes"; the forced config
    version "increases significantly, by tens or hundreds of thousands ... to
    prevent set version collisions".
    [reconfigure with unavailable members](https://www.mongodb.com/docs/manual/tutorial/reconfigure-replica-set-with-unavailable-members/)
  - PostgreSQL: "A server enters standby mode if a `standby.signal` file
    exists in the data directory when the server is started"
    [warm standby, v17](https://www.postgresql.org/docs/17/warm-standby.html).
    So a standby that loses that file starts as a primary (INF: the page does
    not spell out the opposite case). PostgreSQL takes the availability side
    that N3 refuses, and relies on timelines and the operator.
- **Reading (JUDGEMENT):** none of the three leaves a node with intact data and
  no way back. etcd's and MongoDB's overrides are explicit, manual,
  documented as dangerous, and (etcd's restore, MongoDB's version jump) give
  the recovered party a **new** identity or a version that cannot collide with
  the old one. That shape fits SNC's N1/N2 better than D8 (which tried to
  prove the old role from the directory) and better than no override:
  - an explicit one-shot operator verb (not a flag that stays on) re-founds a
    directory whose role file is lost: it mints a **new** space UUID and
    lineage record, so N1 ("created once") and N2 hold for the new lineage and
    the old identity can never be presented twice;
  - the re-founded directory is fenced from every move and join (N4b already
    refuses moving its old block-minted IDs only if they are under a different
    authority; it must also never be admitted to the old space), which is
    exactly Codex's open join-time aliasing item, so the override waits for
    that rule;
  - the verb's use is recorded durably and in the audit output, and it
    refuses while any peer of the old lineage answers (etcd's "will panic if
    other members ... are still alive").
- **Cost:** a new admin verb and one recorded event. It turns D7's permanent
  outage for a standalone primary that lost its role file into an operator
  decision with known risk, instead of a reseed from backup. Not run; nothing
  built. Offered as a direction for cody, not a reopening of D7.

## L3. N4's trust boundary: what established systems pair with a cluster-ID check

- **EXT:** etcd checks the cluster ID on peer requests (already cited in the
  doc, section 2) and separately authenticates peers with TLS:
  `--peer-client-cert-auth` "will check all incoming peer requests from the
  cluster for valid client certificates", and `--peer-cert-allowed-cn`
  admits a member only if its certificate's CN matches exactly.
  [security guide v3.5](https://etcd.io/docs/v3.5/op-guide/security/)
- **SRC:** at `b0082ca` the admin move verbs take the peer's values from the
  driver's request line (`tools/migrate.h:220-259`, `SEAL`/`STAGE`), gated
  only by `current(...)` against the placement's move state. So the value N4
  would compare is the driver's view, relayed; it binds the driver, not the
  peer.
- **JUDGEMENT:** this matches the doc's own reading (N4 is an AFR-G-64
  identity binding). The concrete addition: when AFR-D-07 picks an
  authentication mechanism, N4's peer value should come from the
  authenticated peer (as etcd binds identity to the certificate) or be signed
  by the peer, not relayed by the driver as plain text; otherwise
  authenticating the driver alone still lets an authorized-but-mistaken
  driver assert a lineage. Recorded as a design note for AFR-D-07.

## Per-decision positions (JUDGEMENT; cody has decided, this is for the record)

| # | Duet |
|---|---|
| D1-D4, D6 | agree |
| D5 (N4, N4b) | agree, with L1 as a prerequisite and L3 for AFR-D-07 |
| D7 (N3) | agree that N3 is the right default; recommend the re-founding override of L2 before or with N3 |
| D8 | agree with rejecting it |

## Limits

Nothing in this file was run except the evidence it cites from the
system-object branch. N1-N4 are not built, so no point here was tested
against them. The external pages were read today at the URLs given; a
CockroachDB loss-of-quorum procedure was searched for but not read, so it is
not cited.
