# Duet review: PR #536 (test_fail_closed asks from 127.0.0.2, off the members' TLS handshake pool) at 9c2ac5ba
Head confirmed via the API just before writing: 9c2ac5ba, base 211da643. Test-only, one file. Codex: APPROVE at
9c2ac5ba (22:55 UTC), with the same operator question and an ordering note; Fable narrowed the description at 22:57
(no new push). RelWithDebInfo, 4 vCPU.

## Run here
- test_fail_closed, all 32 scenarios: pass in TLS (4 min) and plain (4 min). admin_pool and f13:f6 in TLS: 3 of 3.
- Break: ASK_FROM back to 127.0.0.1 makes admin_pool fail 3 of 3 (`AssertionError: [None]`, node logs
  `admin: TLS refused 127.0.0.1: handshake pool full, evicted`).

## The root-cause claim, attacked
Code (src/net/tls.cpp, Acceptor::add and victim): one pool of 4 pending handshakes is shared by every address the
process dials (members and witnesses). When full, the victim is taken from the address with the most pending
entries (the new arrival counts for its own address): the first silent one there, else the oldest there.
- Real snc_witness in TLS mode, peers at 127.0.0.1, 127.0.0.2, 127.0.0.3 (three separate member addresses), process
  stopped while connections queue (probes/pr536/run_w.sh, evict2.py). An "operator" dials first from 127.0.0.2,
  then 4 member handshakes arrive:
  - operator on a member's address (127.0.0.2): evicted within 0.15 s, 5 of 5, both when the 4th arrival came from
    127.0.0.2 and when it came from another member's address (127.0.0.1);
  - operator from an address no member uses (127.0.0.9): never evicted, 10 of 10 (strangers' pool).
  CONFIRMED. snc_server's admin port uses the same tls::Acceptor (tools/admin_loop.h:496); the node side is
  INFERRED from that, not run here.
- So an operator running snc_ctl on a member's or witness's host shares the 4 slots, and an arrival from a
  different member can evict it. The original "hits only the test" and "a dialer's newer attempt evicts its own
  older one" do not hold. Fable's narrowed description (22:57) now states the operator case and keeps it open.
  Description line "evicts the oldest" is still loose: it is the busiest address's first silent, else oldest.
- How often this happens in real failovers is UNRESOLVED from our side; Fable's 0 of about 7,800 is not checked here.
  It is an engine question for Cody (e.g. operator certificates in their own pool, or a per-address cap in the
  members' pool), not a reason to hold this test fix.

## Notes (not blocking)
- N-1: agree with Codex: admin_pool orders the ask first with a 50 ms sleep; syncing on its TCP connect would make
  the negative arm deterministic. Fable defers it to the follow-up PR.
- N-2: admin_pool passes trivially in plaintext mode (no handshake pool); its docstring says TLS mode.

**Verdict at 9c2ac5ba: APPROVE (test change). Engine question raised above for Cody.**
