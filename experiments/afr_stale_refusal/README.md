# AFR-R-61: evidence runs

Design: `docs/AFR_STALE_REFUSAL.md`. Real processes on one machine, 2026-12-27, C++ at `07c3c2e2`, `132b1adc` (before
AFR-R-58) and `07c3c2e2` with a scratch patch. `client.cpp` is a caller of the project's own `net::Client`; the driver
builds it.

    python3 repro.py <checkout with build/> near backlog create client race
    GAP=0 python3 repro.py <checkout> client                                 # all links lost at once
    bash <checkout>/tests/tls_suite.sh python3 repro.py <checkout> client    # TLS
    TESTS=<newer checkout>/tests python3 repro.py <older checkout> client    # the helpers of a newer tree

`GAP` (default 0.2 s) is how long shard 0's link is lost before the others. With `GAP` above 0, shard 0 starts few transfers.

- `output.txt`: every run counted in the design's table, in order, by engine. The three creates in `main_arranged` and those in the first runs of
  `old_arranged`, `fix_arranged` and `tls_arranged` used an earlier driver that did not repeat the new request
  while the node was refusing for load; `main_create`, `old_create` and `tls_create` are the complete ones.
- `authority-first.patch`: the scratch patch in the shape of the design's section 4, rev 2 (`rev2_*` in the output).
  `authority-first-first-shape.patch` (`fix_*`) and `authority-first-second-shape.patch` (`min_*`) came before it; the
  second missed the wrong-shard create Codex found. None is a proposed diff.
- `wrong_shard.cpp`: near-create and deposit on a clustered engine without and with authority. Build it like the tests, against
  `libsnc_core.a` of the engine to check, with `include/`, `src/` and `tests/` on the include path.
- `late_copy.py`, output `late_copy.txt`: AFR-R-62, on the built fix. An earlier copy of a deposit arrives after its resend was
  refused by a primary with authority. `python3 late_copy.py <checkout with build/> [same|standby|order]`; it needs the
  `tests/test_two_copy.py` of that checkout.
- Not kept: the earlier runs reported to the coordinator
  (3 of 11 plain cuts with extra deposits). They are not in the table.
