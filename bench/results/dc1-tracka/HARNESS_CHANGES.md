# Track A harness behaviour changes after the criteria freeze

CRITERIA.md is frozen at `8a0f787` and is byte-identical on this branch (`git diff 8a0f787 HEAD --
bench/results/dc1-tracka/CRITERIA.md` is empty). Neither change below touches a threshold, cap, outcome row, matrix row,
guarantee or seed. Both are harness behaviours that CRITERIA.md does not specify, they apply identically to every arm
including SNC, and both were made before any counted run. They are reported next to the results.

## HC-1, 2026-11-28: the owner answers truthfully
- **Change:** `GET /owner` answers `happened` exactly when T-N's log holds an effect for that `call_id` at the time
  of asking, otherwise `did_not_happen`. Before, the draft contract (inherited from AR-1) answered by seed parity.
- **Reason:** with seed parity, an arm that recorded a T-N attempt but was killed before sending it was told
  `happened` on odd seeds, completed with `"owner:happened"` for a T-N that never ran, and failed O-2 through no fault
  of its own (seen with the test arm at A07 seed 5). The plan (3.2) defines the owner as the party that knows the
  outcome; it does not define a seed rule.
- **Commits:** contract `94f6314` (`experiments/tracka/INTERFACES.md`); implementation `abf93ab`
  (`experiments/tracka/tracka/services.py`); checker `abf93ab` (an owner answer that contradicts the T-N log at its
  time makes the run invalid).

## HC-2, 2026-11-28: a worker that exits on its own is restarted
- **Change:** when the live worker exits non-zero and the harness did not kill it, the harness writes `exited`
  (`{worker, code}`) and starts a new worker through the arm's documented recovery entry point, as a process
  supervisor (systemd `Restart=on-failure`) would; at most 20 workers per run.
- **Reason:** plan 3.4 restarts workers after every harness kill but says nothing about a worker that dies by itself.
  Without a supervisor, LangGraph's worker died on a closed connection after the PostgreSQL restart at A12, and the run
  sat until the 5-minute cap, which CRITERIA makes UNRESOLVED. A supervisor turns that into a real test of recovery
  for every arm. It favours no arm: any arm can crash, and each restart is visible in the markers.
- **Commit:** `505fe15` (`experiments/tracka/tracka/run.py`, `experiments/tracka/INTERFACES.md`).

## HC-3, 2026-11-28: the approver posts once per run
- **Change:** the harness runs `deliver` at most once per `(task, action)` per run. A request the arm repeats after
  a restart is logged but not answered again.
- **Reason:** the adequacy author's L3 mutant that drops the delivered approval event on restart passed at A09. The
  harness had posted again on the repeated request, which healed the loss: the event was durable only because the
  harness answered twice, the failure plan section 3 names for AR-1. Plan 3.2 says the approver "posts its decision",
  once.
- **Commit:** `e56a759` (`experiments/tracka/tracka/run.py`, `experiments/tracka/INTERFACES.md`).

## HC-4, 2026-11-28 (checker): a capped run is UNRESOLVED, not invalid
- **Change:** on a `run-end` with status `cap` the harness collects no answers. The checker no longer counts the
  missing `quiesced` marker or answers as invalid, and reports a failure of any clause that reads the answers as
  `unresolved`. Failures of the log-only clauses still count.
- **Reason:** before, every capped run was invalid with answer clauses failing, and "a violation seen in an invalid
  run counts" turned a cap into a violation. That contradicted the frozen rule that a run reaching the 5-minute cap is
  UNRESOLVED (CRITERIA "Run" and "A cap hit"). This change restores the frozen rule; it does not change it.
- **Commit:** `e56a759` (`experiments/tracka/check/check.py`, `CLAUSES.md`, tests).

## HC-5, 2026-11-28 (checker): stale-rejected T-F requests are outside the used-reply set
- **Change:** `U` leaves out T-F requests answered `rejected_stale`, as `O-2.single_exec` already did.
- **Reason:** plan 3.3 exempts "a T-F request the tool rejected". A rejected stale request carrying another reply
  id failed `O-1.one_reply`, `O-2.memory` and `O-2.single_exec` on a correct arm (adequacy L1 false positive on 21
  bases).
- **Commit:** `e56a759`.

HC-3 to HC-5 come from the checker adequacy author's development-scale report (DBOS step 1 and the test arm). None of
them changes a CRITERIA threshold, cap, row, matrix entry, guarantee or seed; CRITERIA.md is still byte-identical
to `8a0f787`.

## HC-6, 2026-11-29: O-5.waits is judged from the start of delivery
- **Change:** the harness stamps each `posted` line with `start`, the clock when it began running the arm's
  `deliver`. `O-5.waits` fails a tool request only if it comes before that `start`, where before it compared with
  the `posted` line's `t`, written when `deliver` returned.
- **Reason:** LangGraph's `deliver` resumes the graph itself (`Command(resume)` then `invoke`), so its tools ran
  after the decision was handed over but before `deliver` returned. It failed O-5.waits at A09-0 and A10-0 although
  it had waited. CLAUSES reading 8 had assumed no worker acts while `deliver` runs. A tool request before delivery
  starts still fails. Applies to every arm. After the change, LangGraph A09-0 and A10-0 pass, and the test arm's
  S-AP smoke runs pass.
- **Decided by:** the coordinator, 2026-11-29, under cody's standing approval.
- **Commit:** `6510ec0` (`tracka/run.py`, `check/check.py`, `check/CLAUSES.md`, `INTERFACES.md`, a regression test).

## HC-7, 2026-11-29 (adequacy method): SNC mutants are planted in a copy of the frozen runtime
- **Change:** an independent adequacy author may read `experiments/ar1` and plant L3 mutants for SNC in a copy of
  the runtime under `adequacy/build/`. The frozen tree (`575f493`, `experiments/ar1/ar1` tree `1a6aef5`) stays
  untouched, and that is checked before and after.
- **Reason:** the first author was allowed to mutate only the SNC adapter. That left no O-1 or O-3 mutant for SNC,
  so SNC's supported O-1 and O-3 clauses had no L3 check.
- **Decided by:** the coordinator, 2026-11-29, under cody's standing approval.

Neither HC-6 nor HC-7 changes a CRITERIA threshold, cap, row, matrix entry, guarantee or seed. CRITERIA.md is still
byte-identical to `8a0f787`.

## HC-8, 2026-11-29 (Codex review of PR #204, item 3): fail-closed runner, VM budget, counted seeds
- **Change:**
  - `tracka/campaign.py` replaces `vm/step1.sh`. It runs `tracka.batch` for each step-1 and step-2 arm. It keeps every arm's exit status and compares each arm's rows with the frozen matrix. A missing row counts as UNRESOLVED, and an arm that failed or is missing rows is incomplete. The final line is `done` only when every arm is complete; otherwise it is `INCOMPLETE`, with exit 1. `summary.json` records all of this.
  - `tracka.batch` refuses a matrix whose sha256 is not the frozen `73b285ff…`.
  - The 30 VM-hour hard budget is enforced as an absolute deadline. The deadline is `vm_started` from the VM's ledger `/srv/tracka-budget.json` plus the hours left in `bench/results/dc1-tracka/VM_BUDGET.json` (cap 30 h, VM hours already spent 0, margin 0.5 h). `batch` stops at the earlier of the deadline and the 3 h set cap. Rows not run are UNRESOLVED, and an arm is not built once the deadline has passed. The ledger is written at the first login, survives reboots, and is shared with every later Track A VM run. Downtime counts against the budget.
  - **Seeds:** for a counted run, `batch` sets the seed string to `tracka:<frozen commit>:<point>:<i>`, which is CRITERIA's `seed(point, i, "tracka:<frozen SHA>")`. The structural choice for seed `i` is the frozen matrix row: delay, release order, approve or deny. Every row runs once in matrix order, and an invalid run is repeated with the same seed, so no seed is reselected after results are seen. Uncounted runs keep the prefix `tracka:8a0f787…` (the CRITERIA freeze), so they never share a seed string with a counted run. The prefix is recorded in the manifest and in each `run.json`.
- **Not counted as VM hours:** bring-up, development runs and checker adequacy so far ran in the cloud development session, not on a rented VM. That includes about 10.3 h of counted-scale adequacy runs on 2026-11-29. They are listed here so that nobody has to infer them.
- **Reason:** Codex's review of PR #204, item 3.
- **Decided by:** Codex review relayed by cody; the corrections are on-site fixes under cody's standing approval.
- **Commit:** this entry's commit (`tracka/campaign.py`, `tracka/batch.py`, `tracka/run.py`, `tests/test_campaign.py`, `vm/COUNTED_VM_CARD.md`, `VM_BUDGET.json`).

HC-8 changes no CRITERIA threshold, cap, row, matrix entry or guarantee. CRITERIA.md is still byte-identical to `8a0f787`.

## HC-9, 2026-11-29 (Codex review of PR #204, item 2): crash-in-window check of durable approval
- **Change:** `experiments/tracka/validation/hc6/hc6.py` adds a validation that every competitor arm must pass
  before its counted runs. It does not change the checker or the matrix. The test runs as follows:
  - start an S-AP run, plain or with the A09 or A10 setup;
  - hold the first tool request after `deliver` starts at receipt;
  - SIGKILL every arm process, `deliver` included; the decision is not re-delivered (HC-3);
  - restart the engines;
  - read the engine's own durable record of the decision: DBOS notifications and recv output, LangGraph checkpoints
    and writes, the Temporal signal event in history, the Restate journal signal;
  - start one fresh worker.

  The arm passes only if the record exists, was written before the first tool request, and the task proceeds on
  the decision without asking again. A negative control, LangGraph with `durability="exit"` on the resume, must
  fail.
- **Result (52 cells, `validation/hc6/results/hc6.jsonl`):**
  - Eight frozen arms were tested: DBOS, Restate, Temporal and LangGraph, each at step 1 and step 2. All eight pass
    at every approve seed in all three setups. The durable record always comes before the first tool request,
    including for LangGraph, whose tools run inside `deliver`.
  - Deny seeds send no tool request, so they never reach the window.
  - The negative control fails at both approve seeds. The decision is lost after a tool request, and the new worker
    asks again and waits until the cap.
- **Limit found, stated rather than hidden:** the checker alone passes the negative control when it is not
  crashed. When it is crashed, only the kill's own O-5.accepted failure shows. So O-5.waits under HC-6 does not
  establish durability before tool requests. This validation does, and CLAUSES reading 8 now says so. A failed
  validation fails that arm's O-5 for Track A. A changed arm must pass the validation again before counted runs.
- **Reason:** Codex's review of PR #204, item 2: "Demonstrate that no tool is executed before the approval becomes
  durable ... Do not silently weaken O-5."
- **Decided by:** Codex review relayed by cody; on-site correction under cody's standing approval.
- **Commit:** this entry's commit.

- **Revision 2 (Codex review rev 2 of PR #204), 2026-11-29:** `validation/hc6/verdict.py` is now a pure function.
  PASS requires all of the following:
  - a durable decision record exists;
  - its persistence time is before the first tool request;
  - its persistence time is before the crash;
  - its persistence time is not before `deliver` started (a time earlier than that means the clocks cannot be
    ordered).

  It checks these before it looks at recovery. A missing time, or a record it can't read, is UNRESOLVED.

  The persistence time comes from the engine:
  - **PostgreSQL engines** (DBOS, LangGraph, Temporal): `pg_xact_commit_timestamp(xmin)` of the rows holding the
    decision, with `track_commit_timestamp` on in validation runs only. xmin is the last writer, so the time is late
    except for PostgreSQL's commit-to-flush latency (microseconds). Soundness rests on the causal order: each tool
    request follows a returned commit. The smallest margin is about 4 ms (DBOS).
  - **Restate:** the journal's `appended_at` is the Bifrost record creation time, which is an early bound. Its
    `state_machine/entries/mod.rs` uses `record_created_at`. So it is kept only as `engine_t`. The persistence bound
    is the return of `deliver`: `append_signal.rs` replies `ReplyOn::Commit`, ingress answers 202 after that, and
    `deliver` fails unless the call is 2xx. This was checked against restate v1.8.1 source.

  Controls are real runs of correct arms (LangGraph and DBOS, plain, seed 0) where the task recovered but the
  validator was fed a missing record or a record 1 ms after the first tool request. All four are rejected for the
  durability reason.

  The test file `validation/hc6/test_verdict.py` has 13 tests.

  Results:
  - `results/hc6-r2.jsonl` (56 rows): every approve cell of DBOS, LangGraph and Temporal PASSes, at step 1 and step
    2, on commit time. The mutant FAILs because there is no record, and the 4 controls FAIL.
  - `results/hc6-r3.jsonl` (12 rows): the Restate cells rerun with the corrected Restate bound. All approve cells
    PASS, with the bound 2.1 to 1291 ms before the first tool request.
  - Every deny cell is window-not-reached.
  - `results/hc6.jsonl` (52 rows) is unchanged.
  - Every record in r2 is 5.7 ms or more after `deliver` starts, so the new lower-bound rule changes no r2 verdict.
  - The Restate rows in `hc6-r2.jsonl` used the early-bound `appended_at`. They are superseded by
    `hc6-r3.jsonl` and are not counted.
  - A focused independent review of `d9aac2c` found the method sound. It raised three non-blocking points: no lower
    bound (now added), Restate millisecond precision (moot under the new Restate bound) and stale docs (fixed). It
    left the Restate source UNRESOLVED. A second review of the delta `bd89ae9` checked the Restate path in the
    v1.8.1 source (`send_signal` → `append_signal` → `ReplyOn::Commit`) and found it SOUND, with no UNRESOLVED
    items.

HC-9 changes no CRITERIA threshold, cap, row, matrix entry or guarantee. CRITERIA.md is still byte-identical to
`8a0f787`.
