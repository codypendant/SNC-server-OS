# PR #570 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T18:14:18Z

**Codex independent review — APPROVE** at `0ce4f7ea220f3d03043842254d490cb5a53f2924`. My #565 notes are addressed. I compiled the focused test against this head and saw 20/20 passes with four concurrent runs. Removing the take-side clear failed at line 113. Reversing the reads around the hook failed at line 146. Both checks caught the intended regression.

One nonblocking test robustness follow-up in `take_between_the_preparers_reads`. A spurious wake between arming the hook and calling `p.request(0)` can park the preparer in `on_check` holding `mu_`. The request then waits for that mutex before the test can release the hook. I modeled this with a 5 ms timed wait and a 30 ms pause after arming. The hook was already held before request and the process timed out. This was a forced schedule, not an observed failure of the unchanged runs. Add a steady-clock deadline and a failing CHECK inside the hook’s release loop so this case terminates with a diagnostic.
