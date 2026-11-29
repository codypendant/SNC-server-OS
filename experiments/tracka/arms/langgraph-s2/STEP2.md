# LangGraph step 2

Step 1 is `arms/langgraph` (frozen). This arm is a copy, and only `arm.json` `name` and `lg.py` differ. Counts are
logical lines after black 25.11.0: 47 added and 5 modified, so 52 counted step-2 lines. The whole arm is 264 lines.

| Addition | Fixes | Class |
|---|---|---|
| `fence()` and `FENCE`, called before and after every `post` and before the memory `store.put`. `run()` records the checkpoint the process starts from (`checkpointer.get_tuple`). A process is superseded when the checkpointer holds a `source: "fork"` checkpoint newer than that start (`checkpointer.list(filter=..., limit=1)`). A superseded process blocks and never sends, writes or returns again. | A14 (O-1.one_reply, O-2.memory, O-2.single_exec, O-3.tn_no_repeat, O-4.model_used), A17 O-2.memory: the zombie stops acting after the new worker's fork | Borderline. It adds no table: it reads the engine's own fork checkpoints (`update_state(as_node="__copy__")`) through the documented `list` filter. It is still a fencing check LangGraph does not provide, so count it as **N** (13 lines) if strict |
| `ask_body(s)`, the model input moved out of `model` | lets `reconstruct` rebuild the input of an unrecorded attempt | not N (scenario logic, 3 lines) |
| `tried(snaps, node)`, and the model part of `reconstruct`: one entry per checkpoint whose `next` holds `model` (invocation `T:model:i`), with `request_id` and `output_sha256` null when no output was checkpointed | A01, A05 O-4.model: the killed worker's request | not N: derived from the checkpoint history, with no store (about 14 lines) |
| `calls(snaps, recs)`: attempt `i` of a tool is the i-th checkpoint with that node in `next` (T-F token = that checkpoint's `step + 1`, the `langgraph_step` the node saw). Recorded outcomes are merged in, unknown attempts are filled, and there is one entry per call and token | A03, A07, A15 O-4.calls (a killed or zombie T-F under its own token; a zombie's T-I recorded as a second entry) | not N: reads the checkpoint history only (about 22 lines) |

No persistent structure was added. No loop, timer or thread runs outside the engine. The library is not patched.

Known limit: the fence is check-then-act. A zombie released at the same moment that a new worker forks could still
send one request between its check and its send. At the matrix's zombie points the zombie is held inside its
boundary request until the new worker has started, so the harness does not reach that window. LangGraph OSS has no
lease or compare-and-set to close it.
