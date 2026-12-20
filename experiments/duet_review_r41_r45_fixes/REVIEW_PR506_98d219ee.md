# Duet review: PR #506 (lease blocks slice 1: tests, benches and CI on a named authority; no behaviour change)
First head 5b9b04ca, final 98d219ee (answers Codex's HOLD at 5b9b04ca on snc_bench). Head confirmed via the API before
writing. No Codex verdict at 98d219ee yet. CI at 98d219ee when written: snc and snc-b2 durability jobs, fast tests,
garnet, role, restate, resp-bench success; TLS process tests and the postgres matrix still running.

## Attacks run (RelWithDebInfo, local)
1. **The new durability check (LB-7) on its own.** Ran bench/durability/snc.py load twice (200 + 200 acknowledged
   creates) on one lone witness, snapshotting the data directory and witness state between the loads, then `check`
   with the mark at the snapshot (CLOCK_MONOTONIC, as dlw.py uses):
   - nothing rolled back: rc 0, block 4295098368 > highest used lease 4295032833.
   - data directory rolled back, witness ahead: rc 0 (200 must-exist accounts present; block above used). Correct.
   - **data and witness state rolled back together (whole-node rollback): the account check passes (bad 0) and the
     new lease check alone fails it (rc 1; block 4295032832 <= used 4295032833).** The check does what it claims.
   - no lease source: the node is refused (rc 2). Fails closed.
2. **"After this PR nothing in the tests starts a node in counter mode."** I added a tripwire to the engine (log every
   non-standby start without lease_blocks, data directory or in-memory) and ran the full ctest at 5b9b04ca:
   **46 counter-mode starts, all from test_lease_authority** (its AD-0/AD-1/AD-2 cases build counter directories by
   running counter mode, e.g. `config(c, true, false)` minting below 2^32; some of the 46 are starts refused before
   minting). test_lease_authority is not in this PR, so the same holds at 98d219ee (INFERRED: file unchanged).
   Zero in-memory counter starts. The PR's own check says "every changed test", which is true; the summary sentence
   "nothing in the tests ... starts a node in it" is not. Slice 2 must convert these to superblock-edit M directories
   (as the design's LB-4 says), or they break when counter mode goes.
3. **Codex's HOLD fix (snc_bench).** test_snc_bench_cli passes. Four breaks of the new parse refusal (removed; pair
   only; source alone enough; ID alone enough): all four caught, each by the refusal assertion.
4. **Full suite at 5b9b04ca (ctest -j6):** 84 of 93 pass; test_pilot fails by design. At 98d219ee, rerun serially:
   test_port_auth_admin/_client, test_health_baseline, test_fail_closed, test_lineage_move, test_s1, test_xnode_proc,
   test_snc_bench_cli pass. test_port_auth failed once more (A8 "no relink: plain byte 8 silent") and then passed 2 of 2;
   the PR does not touch test_port_auth.py. Flaky, cause unknown, not attributed to this PR.
- Not run: the dm-log-writes jobs (CI ran them green at 98d219ee), the Rust differential test, the slice-2 engine
  the PR body mentions.

**Verdict at 98d219ee: APPROVE**, with finding 2 to carry into slice 2 (and the PR text corrected).
