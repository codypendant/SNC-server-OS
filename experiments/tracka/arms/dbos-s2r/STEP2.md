# DBOS step 2 (shortest correct version)

This was derived by the step-2 reviewer from frozen step 1 (`arms/dbos`, tree `ec71cbe`), and is shorter than the
implementer's candidate `arms/dbos-s2`. Plan 3.5 counts the shortest correct version.

| Addition | Fixes | Class |
|---|---|---|
| `DBOS.write_stream("sent", ...)` before each model and tool request | O-4.model, O-4.calls: a request from a killed worker is still visible to `reconstruct`. The write is fenced by DBOS's owner check, so a worker that has lost ownership cannot record a request, and so cannot send one | N: the stream is used as a dispatch record for `reconstruct` |
| `attempt = attempt or DBOS.get_workflow_status(task).dequeued_at`, with the default changed to `attempt=None` | O-4.calls: each dispatch's tool request carries its own attempt id instead of `1` (`dequeued_at` is the documented time of the last dequeue, so it is distinct and increasing per dispatch) | not N: an engine status field |
| `reconstruct` reads the stream (`read_stream`, 0.2 s timeout, `dbos.error.DBOSStreamTimeoutError`), adds model entries with no step output, and rebuilds T-I and T-F entries per token, with every attempt and `unknown` where no step output exists | O-4.model, O-4.calls | N |
| `arm.json` `name` | wiring | configuration |

Change from the reviewer's version: the attempt id uses the documented `dequeued_at`, not `recovery_attempts`,
which DBOS 3.6.0 lists under internal fields. The change was re-run at every matrix point at seeds 0 and 1.
