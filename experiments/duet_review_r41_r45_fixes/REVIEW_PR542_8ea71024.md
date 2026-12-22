# Duet re-review: PR #542 at 8ea71024 (after our and Codex's HOLD at babd6603)
Head confirmed via the API just before writing: 8ea71024 (02:29 UTC), base 2ac41df8. The only change since babd6603
is docs/PORT_AUTHENTICATION_DESIGN.md 10.2 item 14; tests/test_lease_growth.py is unchanged (we ran it plain and TLS
at babd6603). Codex: APPROVE at 8ea71024 (03:52 UTC, posted while we wrote this; both holds resolved).

## Our holds
- F-1 fixed: item 14 now names "the receiving listener's 4 pending-handshake slots, which all configured source
  addresses share", and says the 4-per-source cap applies only to unknown addresses. Matches src/net/tls.cpp
  Acceptor::add (one pool per listener for known addresses; `!k && same >= kPerSource` only for unknown ones) and our
  #536 run (evicted by a different member's arrival, 5 of 5).
- F-2 fixed: no reply may mean the outcome is unknown; retry only reads and explicitly retry-safe operations, and for
  a move or an abort check the resulting state first; an unconfigured source address avoids the contention but does
  not settle an earlier unknown outcome. snc_ctl does have move and abort verbs (tools/snc_ctl.cpp usage). Read.

## Notes (not blocking)
- The text does not say which admin operations are retry-safe; an operator has to know that elsewhere.
- Fable's loss numbers (0 of about 7,800 up to 4 burners) remain unchecked by us.

**Verdict at 8ea71024: APPROVE.**
