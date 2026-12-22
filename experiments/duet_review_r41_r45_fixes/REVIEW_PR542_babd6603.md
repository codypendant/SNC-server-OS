# Duet review: PR #542 (operator TLS asks from a member host, documented limit; test_lease_growth off 127.0.0.1) at babd6603
Head confirmed via the API just before writing: babd6603, base 2ac41df8 (#539 merged). Docs plus one test line.
Codex: HOLD at babd6603 (02:24 UTC) on two wording fixes in 10.2 item 14; we reached the same two points.

## Run here
- test_lease_growth, all 7 cases: plain pass; TLS pass twice (t4h reads a witness at 127.0.0.2 from 127.0.0.100: fine).
- ha() passes ASK_FROM as create_connection's third argument (source_address); the TLS wrapper forwards it. Read.

## F-1 (blocking, wording): the pool is not per host
Item 14 says an operator "shares that host's 4 pending-handshake slots". The 4 slots are one pool per listener for
every configured address together (src/net/tls.cpp Acceptor::add). In our #536 run on a real TLS snc_witness with
members at 127.0.0.1, .2 and .3, an operator dialing from .2 was evicted 5 of 5 when the arrival that filled the pool
came from .1, a different member (REVIEW_PR536_9c2ac5ba.md, probes/pr536/evict2.py). CONFIRMED. An operator reading
"that host's" would think a host with no witness traffic is safe. Codex's wording fixes it.

## F-2 (blocking, wording): "Rerun it" is too broad
The same paragraph says the client cannot tell "closed during the handshake" from "closed after the request was
sent". For a read that is harmless; for a change (move, abort, init) a close after sending leaves the outcome
unknown, and a blind rerun could act twice. Advise rerunning reads and operations known to be safe to repeat, and
checking state before repeating a change. Agree with Codex.

## Checked, holds
- "A client cannot tell": true with this build's settings. Session tickets are off (src/net/tls.cpp:493-494,
  SSL_OP_NO_TICKET and num_tickets 0), so the server sends nothing after its handshake that would prove it read the
  client's Finished. INFERRED that tickets on would give such a signal; not built.
- Dropping the redial: agree.

## Not checked
- 0 of about 7,800 asks lost at up to 4 burners, losses only near 10x oversubscription: Fable's numbers.
- The CI failures on this head (test_lease_authority T16, test_afr_r33_proc t11) are in files this PR does not touch;
  not investigated here.

**Verdict at babd6603: HOLD on F-1 and F-2 (doc wording only). The test line: APPROVE.**
