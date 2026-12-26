# Duet review: PR 692 at `1383b2ec` (AFR-R-56 S2: promotion guard, PROMOTE term, rule RJ)

- Head rechecked. Verdict: **FINDINGS** (F-1 blocking, F-2 test fix).

## Ran (Release build of the head)
- `test_promote_guard.py` full: g1, g6, g7, g8, g11, g12, g14, g15 pass; **g16 failed** (state `(5, 1, 1, True)`:
  degraded at term 1, so no second promotion). g16 alone: 1 fail, 2 pass.
- **F-2, g16 races.** It kills node 1 as soon as node 0 reports `proven=1`, but proof can arrive before the
  primary has READY chosen; with NOT READY still on record the witnesses correctly do not promote. Adding a wait for
  READY (`state()[3] is False`) before the kill: 6/6 pass. Fix the test the same way; the engine behaviour is right.
- **F-1, a wildcard `--host` breaks every witnessed promotion and every `--rejoin` (default derivation read; witness
  answer ran).** `--admin-endpoint` defaults to `--host:--admin-port`. `--host 0.0.0.0` is valid (TLS mode) and the
  server's own messages suggest it ("Pass --host ... (or --host 0.0.0.0)"). Then the endpoint is `0.0.0.0:<port>`,
  which no witness dials. Ran on a live pair (`probes/promote_guard_692/slot_probe.py`): `SLOT <uuid>
  127.0.0.1:<adm>` answers `SLOT 3 ... 1`; `SLOT <uuid> 0.0.0.0:<adm>` answers `NO ambiguous identity`. With that
  answer the main-loop guard refuses every PROMOTE (no automatic failover, one log line), and RJ exits 5. Not run
  end to end in TLS mode (INF). Ask: refuse to start under `--witness` when the default endpoint would be a wildcard
  and `--admin-endpoint` is not given (or check SLOT at start and refuse on "ambiguous identity"), with a test.

## Read
- Guard at execution: accepted request, term + 1, proof unless FORCE, linear SLOT read naming this slot at that term.
  Admin handler checks repeat in the main loop, so an external SIGUSR1 is ignored.
- Without `--witness`, bare PROMOTE is unchanged.
- `read_record` takes the highest version among a majority and refuses on slot disagreement.
- The PR's seven mutants were not rerun here.
