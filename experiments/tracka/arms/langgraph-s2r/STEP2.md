# LangGraph step 2 (shortest correct version)

Derived by the step-2 reviewer from the implementer's candidate `arms/langgraph-s2` (`7743809`), from frozen step 1
(`arms/langgraph`, tree `43fc819`). Only `arm.json` `name` and `lg.py` differ from step 1's copy. Counted after
black 25.11.0: 39 added and 5 modified, so 44 step-2 lines (candidate 52). The whole arm is 256 lines.
Plan 3.5 counts the shortest correct version.

| Addition | Fixes | Class |
|---|---|---|
| `fence(r=None)`, which returns its argument, wraps the request body and the reply of every `post` and the memory written by `store.put`. On its first call a process records the newest `source: "fork"` checkpoint (`checkpointer.list(filter=..., limit=1)`); it is superseded when a newer fork appears, and then blocks and never sends, writes or returns again. `run()` sets `FENCE` (saver, config) | A14 (O-1.one_reply, O-2.memory, O-2.single_exec, O-3.tn_no_repeat, O-4.model_used), A17 O-2.memory | Borderline: reads the engine's own fork checkpoints through a documented filter, but is a fencing check LangGraph lacks, so **N** if strict (10 lines) |
| Model part of `reconstruct`: one entry per checkpoint whose `next` holds `model`; unrecorded attempts reuse the input of a recorded one (identical) | A01, A05 O-4.model | not N: checkpoint history only |
| `calls(snaps, stale)`: attempt i of a tool is the i-th checkpoint with that node in `next`, T-F token = that checkpoint's `step + 1`; recorded outcomes merged, unknown attempts filled | A03, A07, A15 O-4.calls | not N: checkpoint history only |
| `arm.json` `name` | wiring | configuration |

No persistent structure, loop, timer or thread is added; the library is not patched. Unlike the candidate, the fence
does not assume checkpoint ids sort by time.

Reviewer result: 98/98 runs pass (every point at seeds 0 and 1, all 10 seeds of A05 to A08 and A14 to A17), the same
as the candidate. No break found.

Known limit (outside the matrix): the fence is check-then-act. At `zombie_first` seeds the zombie finishes before the
new worker forks; at `new_first` seeds the check after `post` blocks it. The window between a fork and a zombie's
check is not reachable by any matrix schedule. LangGraph OSS has no lease or compare-and-set to close it.
