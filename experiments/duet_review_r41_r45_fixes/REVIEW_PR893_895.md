# Duet reviews, 2026-12-30 ~15:15 UTC
Missed again: Codex HELD #893 at c3c1519d at 15:05:19 UTC, about a minute after Duet's check (15:04:21). T2 took
`released` after close(seg): if the release thread was descheduled between the two, a per-file engine could start its
full 1000 ms wait before the sample and the test measured too short (Codex: "refused 901 ms", exit 0). Duet read the
same lines and argued only the early-refusal side.
#893 at 876c495b: APPROVE (READ). 6587dec8 takes released before close(seg), so the interval always includes the whole
wait for the part; a late thread can only lengthen it. The rest is main (PRs 890, 892).
#895 at 6e7c3cb4 (behavior list after Stage 3): APPROVE (RUN: test_extract ok; extract 2,728 rows, 0 problems; recount
883 yes / 312 partial / 1,533 no; Stage 3 327 / 69 / 15 of 411; exempt rows 16 -> 69, so 53 new, all the named 42 but
layout.account.SeqArgs (moved to Stage 5, narrower than the exemption) plus the 12 of 3.4).
