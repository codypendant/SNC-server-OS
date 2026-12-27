# AFR-R-62: evidence runs

Design: `docs/AFR_LATE_COPY.md`. Real processes on one machine, 2026-12-27, C++ at `9953f316` (PR #765) and the same with
`newest.patch`, a scratch patch and not a proposed diff.

    python3 late_client.py <checkout with build/> [late|control]                            # net::Client, a load refusal
    bash <checkout>/tests/tls_suite.sh python3 late_client.py <checkout> late               # TLS
    python3 late_refused.py <checkout> [same|standby]                                                # raw requests, a business refusal
    python3 probe.py <checkout>                                                             # which answers show a primary
    python3 cost.py <old checkout> <new checkout>                                           # what the check costs a node

`output.txt` holds every run made with these versions. `../afr_stale_refusal/late_copy.py` is the first reproduction, with raw
requests; its relay opens the node's connection only when it delivers, so `newest.patch` does not cover it (design section 5).

**After the build** (`docs/AFR_LATE_COPY.md` section 8): the last part of `output.txt`. `newest.patch` is kept as the record of the design runs.
