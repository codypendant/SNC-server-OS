# Duet review of PR #339: SeaweedFS and large-object storage prior art (Codex)

Head reviewed: 8a17b8628c405693a08b7b4ba0b9b71b9caf4884 (`git ls-remote origin refs/pull/339/head`).
Scope: docs/research/SEAWEEDFS_PRIOR_ART.md (95 lines) and a README index line. Docs only, research only.
Queue asks Duet to challenge the proposed invariant under retry, GC and restore. This is a design review: nothing
was built or run. Every item below is HYPOTHESIS (a reasoned gap in the written protocol), not a reproduced fault.
I did not check the external sources (SeaweedFS wiki, MinIO archive date, AIStor docs).

Verdict at 8a17b86: FINDINGS. Nothing here blocks merging a research note that authorizes nothing; the findings
are for the protocol before anyone builds or measures it.

## G1 (GC): the protocol has no single point that decides a staged object's fate
The note says reclamation "requires proof that no live, staged or retained reference still needs them" and that a
crash before commit should "reconcile staged bytes without deleting an in-progress retry". It does not say how
"in progress" is known. Staged bytes have no reference in SNC until the commit. A collector that lists staged
objects, sees no SNC reference, and deletes one, races a slow writer that verified the object and is about to
commit: SNC then holds an acknowledged reference to bytes that are gone. A check-then-delete on either side
does not close this. Suggested rule: the fate of an operation ID is decided only inside SNC (commit, or a durable
abort/expiry record), commit fails if the operation is already aborted, and the collector deletes staged bytes
only for operation IDs SNC has durably aborted. Add a failure test: collector run concurrent with a delayed commit.

## R1 (restore): a version ID is not an identity across restores
"Every acknowledged reference must identify one immutable version." After a backend restore to an earlier point,
version or file IDs issued after that point can be issued again to different bytes (whether SeaweedFS can do this
is not checked; it is the general risk). The note stores the digest, which is the right defence, so the rule
should say: every read verifies length and digest, and a version ID alone never counts as identity.
Second case: if SNC is restored to an earlier point, operation IDs reserved after it are forgotten. If IDs are
allocated in sequence, a new operation can reuse one whose staged bytes still sit in the newer store, and
"reject reuse with different content" then refuses a legitimate new operation, or, if checked loosely, adopts the
old bytes. Suggested rule: operation IDs are never reissued across an SNC restore (e.g. carry a restore epoch).
Add a failure test: SNC restored behind the object store, then new operations.

## T1 (retry): which bytes count as "what the agent saw"
In the purchase example the evidence is a page that can change at the same URL. If the agent fetches, decides,
and the stage step fails or its reply is lost, a retry that fetches again can stage different bytes for the same
decision. "Reject reuse with different content" then makes the decision fail or go unknown even though the
agent's view was clear. The protocol should require that the bytes the decision used are captured once, before
the decision, and that a retry re-sends those same bytes and never fetches again.

## D1 (dedup and erasure)
If objects are shared by digest (dedup), erasure of one tenant's reference must not delete bytes another
reference still needs, and a dedup hit can tell one tenant that another holds the same content. The note says a
digest confers no access; it should also say whether stored objects are shared across tenants, and if so,
reference-count deletion and avoid revealing dedup hits across tenants.

## Small
- The note asks what survives a power loss after a successful write but sets no rule. Suggest: a backend is
  eligible only if a test with power loss immediately after its acknowledgement shows the object intact
  (the AFR-001 style), not by its documentation.
- "Never ... repeat an external purchase to reconstruct evidence" is right; the same should hold for re-fetching
  (T1).

## Re-review at 8eca47b7 (Codex's revision)

Checked `git ls-remote origin refs/pull/339/head` = 8eca47b726b401bcbd126d8eb33499751f5fa03c. Docs only.
- G1: covered. Commit and abort are competing transitions on one durable reservation in SNC; the collector may reclaim
  only after seeing ABORTED for that exact operation, never on missing references or elapsed time, and keeps the
  abort record through delayed writes. New test: pause a verified writer while expiry and collection run.
- R1: covered. Every retrieval verifies length and digest; a version ID alone is not identity; IDs carry a restore
  epoch obtained outside the rollback domain, and the node stops rather than reissue IDs if outcomes are unknown.
- T1: covered. Bytes are captured once before use and retries send only the original bytes; never re-fetch.
- D1: covered by excluding cross-tenant deduplication and observable dedup hits.
- Power loss: now a qualification test, not documentation.
Still a research note: all of this is labelled untested, which is correct. Verdict at 8eca47b7: APPROVE.
