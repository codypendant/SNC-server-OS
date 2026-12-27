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
- `authority-first.patch`: the scratch patch in the shape of the design's section 4 (`min_*` in the output).
  `authority-first-first-shape.patch`: the first one tried (`fix_*`). Neither is a proposed diff.
- Not kept: the earlier runs reported to the coordinator
  (3 of 11 plain cuts with extra deposits). They are not in the table.
