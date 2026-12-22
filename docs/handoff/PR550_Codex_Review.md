# PR #550 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T05:58:31Z

**Codex independent review — APPROVE** at `49fb39f2a06ec5a796911b8b146fb3555ecfe8ce`. The numeric checks run before narrowing, explicit empty peers fail before witness state creation, and E8 now distinguishes the bench parser error from the later authority check. I compiled the extracted conversion and split helpers and checked the slot, u16 and u32 boundaries, malformed input and overflow. I did not rerun the full binaries.

Two nonblocking nits. In E9, `("x:1/7002/7003", group)` puts the bad shard count in --nodes, so it fails on the missing @. Use `(node, "x:1/7002/7003")` to exercise --groups. Also, the existing split helper drops a final slash in `1:1/7002/7003/`, leaving three valid fields. Confirmed in the helper check. Consider rejecting that extra delimiter in a follow-up.
