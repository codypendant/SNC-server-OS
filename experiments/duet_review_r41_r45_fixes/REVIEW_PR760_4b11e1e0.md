# Duet review: PR #760 at 4b11e1e0e71cc1147086902fdd4da3b2c16d76a6

Verdict: **FINDINGS** at `4b11e1e0`. The defect is real and reproduced. The design needs amendments before a
build go. Docs, experiment and register only; no engine code in the PR.
Codex: HOLD on section 4 sufficiency at the same head (static): a sequenced near-create whose near object is in
a foreign slot gets `E_MOVED` from the stale map before any authority check (shard.cpp create, `foreign_slot`).
I confirm that path by reading (INF, not run: needs a clustered setup). RA-6 No for now from Codex.
Head rechecked just before finishing: unchanged.

## Ran (RUN). Engine of main 2e47afb2 (identical src/tools to 07c3c2e2 and to this head; checked with git diff).
repro.py copied to probes/afr/ with only the OpenSSL path changed (/opt -> /home/user).
- Current engine, `client` (arranged cut, GAP 0.2), 3 runs: extra deposits 0, **43**, **44** (made 78-79;
  probe "node 0 E_OVERLOADED" in 3/3). TLS `client`, 1 run: **43** extra on 79.
- Current engine, `create`, 1 run: node 0 answered plain `E_OVERLOADED`; resent as new -> **2 objects for one create**.
- Scratch fix (authority-first.patch, built separately), `client` 3 runs: extra 0/0/0, probe `E_STALE`;
  `create`: node 0 `E_STALE`; `backlog`: read, probe, resend and new deposit all `E_STALE`.
- `near` on current / fix / mutant (fix without condition 3): current "OK replayed", fix "E_STALE",
  mutant "OK replayed" -> the near probe catches removal of condition 3.

## Root cause (FACT-SRC, read at 4b11e1e0)
shard.cpp `Shard::execute`: the `in_flight > kEmitBacklog` gate (replay_if_seen, else plain E_OVERLOADED)
runs before `run_exec`'s `authorized()` check; `followups_refuse` (creates, deletes) likewise before `run`'s.
Confirmed. Also seen in that gate path and not in the design's table: `replay_if_seen` answers
`E_SESSION_EXPIRED` for a session the cut-off node does not hold (e.g. one opened on the new primary),
before authority. The fix's condition 1 covers it; it should be a row and a test.

## Attack on the design
Checked against the refusal paths a cut-off primary can take (reading):
- fencing / term change: `withdrawn_` -> E_STANDBY/E_FENCED before the gate; client fails over with the same
  sequence. Covered.
- lease expiry: the case itself; fixed by conditions 1-3 (RUN on the scratch fix).
- NOT READY: `authorized()` is true only while witnesses hold NOT READY at its term, when no promotion can
  happen, so its refusals are true. Covered (INF).
- restart: a primary restarted while its standby is gone exits 11 and serves nothing (RUN once, in #757's
  probe A, plain mode). With `--resume-single-copy` not checked. Note `authorized()` returns true when
  `sender_` is null; I did not establish whether a serving primary under witnesses can have none (UNRESOLVED).
- F1 (Codex's, confirmed by reading): sequenced near-create into a foreign slot -> E_MOVED without authority.
- F2 (INF): "Why this is enough" proves only that nothing newer was applied *before* c. A plain refusal also
  promises nothing will apply later. An earlier unanswered copy still unread elsewhere breaks that: section 8
  names the same-node buffer; the same holds for a copy sitting unread at the standby across its promotion,
  if its loop is blocked longer than the client's timeout. Not run. The argument should be qualified and
  section 8 widened to both cases.
- F3: condition 3's own harm is not shown: on the current engine the near-create resend on a cut-off node
  answered a true "OK replayed" (RUN). Keep it as the lease-rule fix (5.1), but label it so.
- F4: deletes go through `followups_refuse` too; the build's test 1 should include one.

## Decisions
- RA-1 **Yes**: reproduced, 2/3 runs plain, 1/1 TLS, 1/1 create.
- RA-2 **Yes**, with Codex's foreign-slot amendment and the E_SESSION_EXPIRED row.
- RA-3 **Yes** to correcting both texts; **Defer** "no client change" as a closing claim until F2/section 8 is checked.
- RA-4 **Yes**: E_STALE is known to both versions; coverage only after both nodes run the fix.
- RA-5 **Defer**: no authority to check without witnesses; stays under R-10/R-11.
- RA-6 **No for now**: after the section 4 amendment, yes to one C++ PR with section 7 plus a clustered
  foreign-slot test, an above-gate unknown-session test and a delete.

## Not run
Clustered groups (F1), `--resume-single-copy` restart, the buffered-copy cases (F2), plain-cut (GAP=0) runs,
pre-AFR-R-58 engine runs, separate machines.
