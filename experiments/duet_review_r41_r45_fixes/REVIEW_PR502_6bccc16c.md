# Duet review: PR #502 (design: lease blocks from first start, counter mode retired; PROPOSED, docs only) at 6bccc16c
Base main 3bfe5e22 (#498 merged). Head confirmed via the API before writing. No Codex or Fable comment on #502 yet.

## Ran (main 3bfe5e2, RelWithDebInfo; one snc_witness with no --peers, in-memory snc_server --leases)
- One-member witness serves leases; `snc_ctl lease-authority` prints its ID. CONFIRMED.
- In-memory node named A, started twice: blocks 2^32.. and 2^32+65536.. (a fresh block per start, B-4). CONFIRMED.
- Witness state deleted, witness re-created with --new-state 1 (new ID B):
  - node still named A: refused, "not the one this cluster names" (B-1 / LB-2 hold). CONFIRMED.
  - node not named: got block 2^32+65536.., **the same block start 2 used**: IDs reissued. CONFIRMED (this is why LB-2
    is needed).
  - node named with the re-read ID B: accepted. CONFIRMED.
- Source facts spot-checked true: in-memory lease_base starts at 1 (engine.cpp:696 hooks), multi-group and replicated
  refusals (:770, :794), counter warning (:1278).

## Findings
- **D-1 (should change before LB-4): the pin is only as good as where the ID comes from.** LB-3's own recipe gets
  the ID from the witness (`snc_ctl ... lease-authority`). A launcher or supervisor that does that at every start,
  the natural way to script it, passes the re-created witness's new ID and the node accepts it (run above). For a data
  directory the superblock still pins (fresh directory aside, B-16), but an in-memory node has no second pin, so it is
  back to today's repeat. The design should (a) say the ID is recorded once in the node's configuration and never
  read from the authority at start, (b) add a LB-T2b case "ID re-read after re-creation" stating the expected result
  honestly (accepted: residual, like B-2), and (c) consider a pin outside the witness for in-memory nodes, or list
  this under section 7 as open.
- **D-2 (minor): a refused start still burns a block.** In the run, the refused named-A start took a block before the
  identity check; the gap is harmless (as B-15) but worth one line in B-1.
- Not run (INF): the TLS self-dial trap, the growth-to-pair procedure, the durability-job layout (B-12), start latency.
  The design labels these the same way.

## Owner decisions
LB-1, LB-3: agree (the repeat on in-memory restart is real today). LB-2: agree, given the design's INF that no
production counter directory exists; that INF should be checked with cody, since it is his data.

**Verdict at 6bccc16c: FINDINGS** (D-1 to fold in before a build is authorized; direction agreed).
