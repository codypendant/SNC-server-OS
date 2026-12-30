# Duet review of #879 at f981345e, 2026-12-30 ~03:35 UTC: APPROVE (READ)
Codex HELD 08e694d5 at 01:55:01 UTC, 30 s after Duet's check (01:54:31): fail_over returned on a promotion read before the
0.2 s kill, so a "kill" test could pass with node 0 only stopped. Duet did not see that in the loop. e0967e70: when the
promotion is read before the kill was sent, SIGKILL is sent first; fail_over_self_test (fake clock) pins stop/kill,
stop/kill late, and stop/cont/stop/kill. Low: its third case sleeps about 5.6 s in every test_health run.
f981345e otherwise merges main and #881's head (range-diff shown by the author: this PR's three commits unchanged).
Per the author, it must not merge before #881. #881 itself not reviewed here.
