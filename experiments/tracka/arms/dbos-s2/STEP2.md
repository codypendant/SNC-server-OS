# DBOS step 2

Copy of `arms/dbos` (step 1, tree ec71cbe) with the smallest additions that pass O-1 to O-5.

| # | Addition | Fixes | Class |
|---|---|---|---|
| 1 | `model` step writes `{"tool": "model", "invocation_id"}` to the workflow's DBOS stream `sent` (`DBOS.write_stream` from a step) before it posts to the stub | `O-4.model` (A01, A05, A14): a request sent by a killed or stopped worker left no step output | N: an engine feature, but used as a key that records dispatches for `reconstruct` (CRITERIA example "a table or key that records attempts") |
| 2 | `tool` step writes the full request to the same stream before it posts (T-I, T-F) | `O-4.calls` (A02, A03, A06, A07, A11, A15, A16): the killed attempt was not recorded | N, as 1 |
| 3 | `tool` sends `attempt = WorkflowStatus.recovery_attempts` (DBOS's own dispatch count of the workflow) instead of a constant `1`; T-N still passes its own loop counter | `O-4.calls`: a resend reused `attempt=1` | not N: a documented status field, used as provided |
| 4 | `reconstruct` reads the stream (`DBOSClient.read_stream`) and adds one `model` entry with null `request_id` per dispatch without a step output, and builds T-I/T-F entries per `(tool, token)` with every attempt, the outcome taken from the step output of that attempt or `unknown`; `sent_log` is the stream read | `O-4.model`, `O-4.calls` | N: reads the structure of 1 and 2 |
| 5 | constant `SENT`, its import, the `arm.json` name `dbos-s2` | none (wiring) | not N |

The stream write runs inside the step and is fenced by DBOS's workflow ownership check, so a zombie whose
workflow was taken over cannot record, and so cannot send, a later request; the attempt number is read before the
write, so two live executions never share one.
