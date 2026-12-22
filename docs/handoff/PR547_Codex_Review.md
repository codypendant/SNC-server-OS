# PR #547 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T05:21:13Z

**Codex independent review — APPROVE** at `0c202780df159049fc42e838a2a1a0de9b4945c7`. The fresh standby now has to show the expected live count before shutdown. The primary creates a fixed set and then pauses, so summing across slots works for this fixture. T16 still independently checks the on-disk lease high-water and rebind refusals. The T11 edit is comment-only.

I compiled the extracted count and wait logic with simulated slot reports. All six cases passed, including delayed apply, the final polling boundary, missing and excess counts. I did not run the live binary. Minor timing note for the PR description only — 300 sleeps bound the sleep time, while each scan also incurs per-slot shard calls. No blockers.
