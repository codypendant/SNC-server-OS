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

## After the fix (S1, OPEN sessions)

`session_expiry.py` speaks the pre-fix protocol (`client_id` prefix) and is kept as the evidence
above. `session_open.py` runs the same cases on the OPEN protocol, plus `pending` (five deposits
sent on one connection, answers never read, primary killed, each resent to the promoted node) and
an optional session TTL (`--session-ttl-s`) to reach the far side of the SE-4 grace. Each run must
move the balance by 100 per deposit exactly once. Branch `claude/session-open-s1`, 2026-12-27.

    SNC_BUILD=build python3 experiments/afr_session_expiry/session_open.py MODE OFFSET 3 EXPECT [TTL]

| Case | Result | Output |
|---|---|---|
| step +7,200 s, TTL 3600 (inside the grace after start) | replayed, once, 3 of 3 | `output_open_step_7200.txt` |
| step +7,200 s, TTL 2 (grace over) | `E_SESSION_EXPIRED`, once, 3 of 3 | `output_open_step_7200_ttl2.txt` |
| step control, no step | replayed, once, 3 of 3 | `output_open_step_0.txt` |
| skew +7,200 s, TTL 3600 (inside the grace after promotion) | replayed, once, 3 of 3 | `output_open_skew_7200.txt` |
| skew +7,200 s, TTL 2 (grace over) | `E_SESSION_EXPIRED`, once, 3 of 3 | `output_open_skew_7200_ttl2.txt` |
| skew control | replayed, once, 3 of 3 | `output_open_skew_0.txt` |
| pending, skew +7,200 s | seq 5 replayed, 1-4 `E_REPLAYED_OLD`; 5 of 5 applied once, 3 of 3 | `output_open_pending_7200.txt` |
| pending, no skew | same, 3 of 3 | `output_open_pending_0.txt` |
| pending, skew +7,200 s, TTL 2 | all five `E_SESSION_EXPIRED`; 5 of 5 applied once, 3 of 3 | `output_open_pending_7200_ttl2.txt` |

`legacy_session.py` (needs `SNC_OLD_BUILD`, run against `454b910b`): a session made by the old
build is never matched by the new one, even named by its ObjectID; 3 of 3,
`output_legacy_session.txt`.

Mutants, each built and run against the check named (all caught):

| Mutant | Caught by |
|---|---|
| a session not held runs the request as new work (no refusal) | `test_net` (unknown session) |
| the SE-4 grace on the wall clock instead of CLOCK_BOOTTIME | `session_open.py step 7200 replayed` (refused instead) |
| a legacy session (`client_id != 0`) eligible | `legacy_session.py` (seq 1 replayed, seq 2 ran) |
| `seq 0` accepted | `test_net` |
| `net::Client` resends in-doubt requests on the new session | `test_net` session expiry case |

Not covered by a test: indexing `client_id == 0` (memory only; no index size is observable), and
"`record_session` creates" separately from the first mutant (it is unreachable once the refusal
runs first).
