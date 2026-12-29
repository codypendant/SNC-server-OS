# Duet review of #860 at 862b0d35 (test only), 2026-12-29 ~14:40 UTC: APPROVE (READ, short review)
X28: each try stalls p->o, waits up to 1 s for a reply and an END queued after the mark on the same connection with
>= 64*64 queued (same condition as before: below that, the marks move up), else unstalls, waits for p->o to drain and
stalls again, inside the same overall limit. A stall that never yields the order still fails. test_ports: binds in a
block free_ports just returned and points the cursor at it. Low note: the 30 s drain wait inside the loop can use up most
of the 60 s limit after a slow drain, making the failure message a drain timeout rather than X28's own.
