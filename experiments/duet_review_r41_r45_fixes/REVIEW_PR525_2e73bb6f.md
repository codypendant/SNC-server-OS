# Duet re-review: PR #525 at 2e73bb6f (after our HOLD at 1287d680 and Codex's HOLD at 204ab3f3)
Head confirmed via the API just before writing: 2e73bb6f (18:21 UTC). Codex: HOLD at 204ab3f3 (18:20 UTC), no
verdict yet at 2e73bb6f. Test-only; binaries are da07092a's engine code. RelWithDebInfo, 4 vCPU.

## Our F-1 (1287d680): fixed. CONFIRMED
- Our spurious NOT READY mutant (probes/pr525/mutant_spurious_not_ready.patch, drive_mut.py) at 204ab3f3 and at
  2e73bb6f: FAIL "node 1 not promoted", node 0's NOT READY line printed, exit 1.
- Forced 3 s standby stall (drive_stall.py): SETUP-INVALID, exit 1. Unchanged scenario (drive_s10.py): PASS.
- Break: dropping the log condition from degraded_before_kill makes c0_setup_invalid FAIL on "not ready",
  "grant then not ready" and "no line".
- t4r now writes 4 objects after READY at term 1: 16 served at term 2, plain and TLS.
- Run at these heads: test_lease_growth plain and TLS; test_sync_readiness c0, s10, s10b, s5 plain and c0, s10, s10b
  TLS; test_ready_order c3_two_failovers plain (the other caller of first_failover): all pass.
- Codex's two cases at 204ab3f3 (grant with no READY line, a conflicting newer report) are handled at 2e73bb6f and
  in c0. Read; c0 passes.

## F-2 (blocking on the label): a crashed standby is labeled "standby stall"
probes/pr525/drive_crash.py sends node 1 SIGABRT right after the term-0 READY read (standing in for a standby that
aborts), waits 2 s, then runs the unchanged scenario. Node 0 logs only `granted, continuing without the standby`
after its READY, so at 204ab3f3 and at 2e73bb6f the verdict is **SETUP-INVALID "node 0 degraded (standby stall)"**,
exit 1. CONFIRMED (one run each head). A standby process that died is a product failure, not setup timing.
Suggested fix: SETUP-INVALID also needs node 1 still running at the check (pr.nodes[1].p.poll() is None); else FAIL.

## F-3 (same label, shown on the helper only): the anchor is the last READY line, not the READY the test read
degraded_before_kill((3,0,0,False), [(6,0,0,True)]*3, [READY after v=2, NOT READY (the standby lost acknowledged
records) at v=4, READY after v=4, GRANTED]) returns (6,0,0,True), i.e. SETUP-INVALID, though node 0 recorded a
"lost acknowledged records" NOT READY after the READY the test read. CONFIRMED on the helper; not reproduced
end to end (needs a regression and a stall in the same 2 s). Suggested fix: count every node 0 witness line after
the first READY line, or refuse the label if any NOT READY other than "this primary started" appears at term 0.

**Verdict at 2e73bb6f: HOLD on F-2 (and F-3, same fix area). t4r, t4z and E7: APPROVE as written.**
