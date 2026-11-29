# Classifier A: notes

Labelled the frozen trees dbos `ec71cbe`, restate `bf8dc1e`, temporal `c41dd8e` and langgraph `43fc819` (checked with
`git rev-parse HEAD:experiments/tracka/arms/<arm>`). Line numbers are those of the files at HEAD, before any formatter.
Every non-blank line of every tracked file is labelled, except `*.lock`, `.gitignore` and `rust-toolchain.toml`.

**Result.** No line in any of the four arms is N. Each arm keeps everything it needs for O-1 to O-5 inside structures the
engine already has, and recovery and takeover run through the engine's own entry points. No arm creates an attempt log,
a dedupe table, a fencing record, a model-input store or a history store, and none runs a scanner, timer or background
loop of its own.

## Readings chosen where 3.5 is open

1. **Data an arm puts in an engine step output is not N.** The worked examples list "a table or key that records ...
   model inputs" as N, and "step outputs, journals ... used as the engine provides them" as not N. When an arm puts
   extra fields into the value an engine step already returns and persists, I read that as using the step output. It
   does not create a structure. Cases:
   - LangGraph `model` node output carries `input` (lg.py 76);
   - tool node outputs carry `attempts` (lg.py 111-125);
   - the Restate `ctx.run` results carry `attempt`, `token` and `owner` (main.rs 77, 126-127).

   A dedicated table, a K/V key or a state channel whose only content is attempts or inputs would have been N. None
   exists: the LangGraph `model`, `ti`, `tf` and `tn` channels hold the step results the scenario uses downstream (the
   reply id and the effects).
2. **Reading an engine's own introspection tables or history is not N.** Restate derives attempt numbers and the T-F
   token from `sys_invocation` and `sys_journal` through the admin SQL API (main.rs 43-52). LangGraph counts tries from
   `get_state_history`. Temporal walks the Continue-As-New chain of Event Histories. These structures belong to the
   engine, and the arm only reads them.
3. **Retry loops written inside workflow code are not N.** DBOS `tn` (app.py 98-105), Temporal `retry` and `tn`
   (agent.py 72-79, 129-138) and the Temporal entity loop (agent.py 54-61) each run inside the engine's workflow API,
   and every iteration is a durable step or activity. They carry out the scenario's owner and resend rule. They do not
   scan for unfinished work outside the engine.
4. **Restate `deliver` reads the approver log** to find the awakeable id (main.rs 219-225). This is a one-shot lookup
   for the ingress correlation that INTERFACES.md explicitly allows. It is not a loop or scan for work, so it is
   not N.
5. **The LangGraph `Stale` exception** (lg.py 52-53, 126-127) uses the checkpointer's own persisted task errors to keep
   the rejected T-F record. That is an engine feature, so it is not N.
6. **The DBOS `task` table** holds the task's id, agent and status, which is task state (application data), so it is
   not N. The DDL that creates it and the `agent` table is not N for the same reason.
7. **Engine bring-up is configuration, not N.** This covers the Temporal server YAML, `temporal-sql-tool`
   schema setup, DBOS and LangGraph `migrate`/`setup`, and Restate deployment registration. Each one creates the
   engine's own persistence, not an N structure.
8. **Deriving the T-F token from engine values is not N.** The arms use DBOS `dequeued_at`, Restate
   `last_start_at`, Temporal `workflow.time_ns()` and LangGraph `langgraph_step`. These are values the engine already
   keeps, so no fencing record is created.
