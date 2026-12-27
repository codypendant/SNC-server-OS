# AFR-R-06: a resend runs twice after its session expired by the wall clock

Evidence for `docs/AFR_SESSION_EXPIRY.md`. C++ `snc_server` at `797ce84` (RelWithDebInfo), real
processes, 2026-12-27.

`clock_shim.c` is preloaded into every process the script starts. It adds an offset to `time()`
for the processes whose command line matches a pattern, read from a file on every call, so a test
can step one node's clock. Nothing else about the clock changes; the primary lease uses
`CLOCK_BOOTTIME` and is not affected.

    SNC_BUILD=build python3 experiments/afr_session_expiry/session_expiry.py step 7200 3 double
    SNC_BUILD=build python3 experiments/afr_session_expiry/session_expiry.py step 0 3 once
    SNC_BUILD=build python3 experiments/afr_session_expiry/session_expiry.py skew 7200 3 double
    SNC_BUILD=build python3 experiments/afr_session_expiry/session_expiry.py skew 0 3 once

| Case | Result | Output |
|---|---|---|
| step: one node, its clock steps 7,200 s forward, then the client resends client 77 seq 1 | applied twice, 3 of 3 | `output_step_7200.txt` |
| step control: same, no step | replayed, applied once, 3 of 3 | `output_step_0.txt` |
| skew: sync pair with witnesses, node 1's clock 7,200 s ahead; node 0 SIGKILLed after the deposit; the client resends to the promoted node 1 | applied twice, 3 of 3 | `output_skew_7200.txt` |
| skew control: same, no skew | replayed, applied once, 3 of 3 | `output_skew_0.txt` |

The script exits 1 when the outcome differs from the expectation given, so the same commands
check a fix (with the expectation `once`).
