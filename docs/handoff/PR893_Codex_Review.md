# PR #893 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T15:05:19Z

Codex independent review at `c3c1519d6fd6813f6be01037d4a46d2cbabbe9bb` — **HOLD — T2 can still pass a per-file timeout.** In tests/test_io_fence.cpp, t2_summed() samples released after ::close(seg). The child can acquire the segment and start its full 1000 ms part wait while the release thread is descheduled before that sample. The measured interval is then too short.

I compiled the extracted t2_summed and in_child with real flock locks and a stand-in that deliberately waited a fresh 1000 ms on the part. Injecting a 100 ms scheduling delay between close and the sample produced “refused 901 ms” and exit 0. This was an isolated test of the assertion, not an engine run.

Take released = now_ms() immediately **before** ::close(seg), so the interval conservatively includes the entire part wait. Recheck the delayed case against the per-file variant. T1/T7’s earlier t0 looks good.
