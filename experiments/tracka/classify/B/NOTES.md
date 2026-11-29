# Classifier B notes: Track A, plan 3.5

Trees checked before labelling: dbos `ec71cbe`, restate `bf8dc1e`, temporal `c41dd8e`, langgraph `43fc819`. Labels
were taken from `git show HEAD:<path>`, and the working tree matched HEAD. Lock files, `.gitignore` and
`rust-toolchain.toml` are excluded. Every other non-blank line is labelled.

Result: no line in any of the four arms is N. I found no arm-created table, key, file or channel whose purpose is
attempts, dispatches, fencing, stored model inputs or history, and no loop, scan, timer or background task outside
the engine's APIs.

## Places where 3.5 leaves room, and the reading I used

1. **A "loop outside the engine's APIs" means a mechanism loop,** such as a poller, a scanner for unfinished work, a
   lease timer or a background thread. Control flow inside durable workflow code is not that kind of loop. So these
   are not N:
   - DBOS `tn()` (resend T-N as child workflows until the owner says it happened);
   - Temporal `retry()` and `tn()` (retry by scheduling a new Activity in workflow code);
   - Temporal's entity `while True` with `wait_condition` and Continue-As-New.

   They run inside the engine's workflow execution, and each iteration is an engine Activity or child workflow. The
   T-N resend after the owner's answer is the scenario's own rule (INTERFACES: "did_not_happen lets it send T-N
   again"). `threading.Event().wait()` (DBOS, LangGraph) only keeps the worker process up; it scans nothing.
2. **Extra fields in a step output are still a step output.** Some arms put the attempt number, token, request body
   or model input in the value a step returns:
   - Restate's `ctx.run` results carry `attempt`;
   - DBOS `tool` returns the request;
   - LangGraph's `model`, `ti`, `tf` and `tn` channel updates carry `input` and `attempts`.

   That value is journalled or checkpointed by the engine, as the engine provides. The same key also carries the
   scenario's data (the reply id and effects used downstream). So the arm has not created a structure for O-4. I
   would label a separate key or channel used only for reconstruction N; none exists.
3. **Reading the engine's own records is an engine feature.** These count as engine history (3.3 rule) and are not
   N:
   - Restate's `attempt()` and `reconstruct` SQL over `sys_invocation`, `sys_journal` and `sys_journal_events`
     through the admin query API;
   - Temporal's Event History walk across Continue-As-New runs;
   - DBOS `list_workflow_steps` and `get_status`;
   - LangGraph's `get_state_history`, including the `tries` counter and the parsing of stored task errors.

   The structure is the engine's, not the arm's.
4. **LangGraph's `Stale` exception** carries the rejected T-F record. The checkpointer keeps it as the task's error.
   That is the engine's own error storage, not a structure the arm declares, so it is not N.
5. **Token derivations** are counted code but not N, because they use an engine value:
   - DBOS `dequeued_at`;
   - Restate `last_start_at`;
   - Temporal `workflow.time_ns()`;
   - LangGraph `langgraph_step` with the `__copy__` fork.

   None of them writes a fencing record of its own.
6. **Application tables and keys are not N:** DBOS `agent` and `task`, Restate K/V `memory` and `task`, the Temporal
   memo, and the LangGraph Store item `memory`. They hold agent memory and task state, and the DDL for DBOS's two
   tables is not N for the same reason.
7. **Restate's `deliver`** reads the shared approver log to find the awakeable id. That log is a harness log the
   interface allows the arm to read; the read is a one-shot lookup, and the arm created no structure for it. Not N.
8. **Temporal's server YAML and `temporal-sql-tool` schema steps** create the engine's own persistence. That is
   configuration, not an N structure.
9. Comment and punctuation-only lines are labelled `not N` like their neighbours. The `why` text is given per line
   range, as a short reason.

## Step 2

Trees checked before labelling: dbos-s2r `32f4556`, restate-s2r `60661ad`, langgraph-s2r `a581ee8`, temporal-s2
`3384077`. Labels were taken from `git show HEAD:<path>`. Lines unchanged from the step-1 parent keep their step-1
label and reason (matched by a line diff against the parent tree). Only new or modified lines were judged afresh.
`STEP2.md` is excluded, unread: it is the authors' prose, not code. Same exclusions as step 1 otherwise.

Result: N lines are dbos-s2r 19 (`app.py` 33, 61; `arm.py` 115, 117-132), restate-s2r 0, langgraph-s2r 0,
temporal-s2 0. Readings 1 to 9 are unchanged. Step 2 adds two readings.

S1. **An engine primitive used as a dedicated dispatch or attempt log is N.** DBOS-s2r writes
    `DBOS.write_stream("sent", ...)` before each model call and each tool request. Reconstruct then reads that stream
    to rebuild attempts that have no step output. A DBOS stream is an engine feature, like `send`/`recv` and events.
    But this stream is a key the arm names and creates, it holds only dispatch records, and its only reader is
    `reconstruct`. That matches the worked example "a table or key that records attempts, dispatches ... for
    reconstruct", which is N whatever primitive backs the key. So the two writes are N. The reconstruct block that
    reads the stream and merges it with the step-derived calls (`arm.py` 115-132, including the `error` import, `try`
    and `pass`, used only for that read) is N. This refines reading 2 ("a separate key or channel used only for
    reconstruction" is N); it is the first case of it. The `attempt = ... dequeued_at` default (`app.py` 57) stays not
    N under reading 5.
S2. **A fence that only reads the engine's own records is not N,** even when its sole purpose is fencing. N needs an
    arm-created persistent structure, or a loop, scan, timer or task outside the engine. A fence built only on engine
    state has neither.
    - Restate-s2r `superseded()` counts journalled `Run` commands in `sys_journal` against
      `sys_invocation.last_start_at`. That is engine history (reading 3).
    - Its `while reply["kind"] == "superseded"` loop runs in the durable handler. Each pass is a journalled `ctx.run`
      (reading 1), so it is not a mechanism loop.
    - LangGraph-s2r `fence()` lists the checkpointer's own `source: fork` checkpoints. It parks a stale process with
      `threading.Event().wait()`.
      - The `FENCE` dict is in process, not persistent: it holds the saver handle and the fork ids seen at start.
      - The wait is a one-shot block. It does not poll, scan or wake.
    - Wrapping `post` and the Store write in `fence()` does not change those lines' class. The Store item is still
      application data (reading 6).

All other new lines are reconstruct code over engine history (restate journal outputs, LangGraph
`get_state_history` and stored task errors, Temporal Event History) or `arm.json` configuration text. None is N.
