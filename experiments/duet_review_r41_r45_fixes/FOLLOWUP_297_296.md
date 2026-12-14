# Duet follow-up: #297 at f63f7dbc and #296 at cd9b73be

Main at the time: 8d51fd4a. Single runs, loopback, Release, one shard, Linux.

| Item | Commit | Verdict |
|---|---|---|
| #297 (cap removed) | f63f7dbc | APPROVE (Q1 resolved), with note N1 |
| #296 (busiest-address eviction) | cd9b73be | FINDINGS: H1 |

## #297: Q1 resolved (CONFIRMED)

The 1024 cap is gone (src/net/conn_set.cpp, include/snc/net.h). test_net and test_conn_set pass.
probes/p41_slots.py: 1100 idle, and 1100 half-closed never-reading, connections held; a new client is
answered both at once and after 10 s. Main's reproducers: f3_unread.py 40 3 gives 0.19 s CPU per 3 s idle
and another client served in 1 ms; f5a_halfclose.py 20 answers 20 of 20 both ways.

N1 (CONFIRMED, not a regression): at the process fd limit the accept loop spins. probes/p41_fdlimit.py
sets the server's limit to 256 with prlimit and holds 400 idle connects: the server uses 3.01 s CPU per
3 s and a new client times out; after release it recovers (0.18 s CPU, client answered). Base 61e5b3d
does exactly the same (3.01 s, timeout, recovers). So the lockout Q1 described still exists at the fd
limit instead of 1024, plus a busy core. With a default soft limit of 1024 (common on Linux, HYPOTHESIS
about deployments) that is about the same number. The open item docs already record (idle deadlines)
covers the lockout; the spin needs its own fix (for example stop polling the listen fd on EMFILE for a
short time, or keep a reserve fd).

## #296: H1, eviction by busiest address fails with 4 source addresses (CONFIRMED)

src/core/replication.cpp Receiver::poll: when pending_ is full (kMaxPending = 4) it closes the oldest
entry from the address holding the most pending entries, counting the newcomer's address. When the 4
pending entries come from 4 different addresses and the newcomer from a fifth or from one of them, the
counts tie and index 0, the oldest, is closed, which can be the primary.

Repro: probes/p42_multi_src.py is Fable's r42_delayed_hello.py with the strays' source rotated over N
loopback addresses (127.0.0.2 onward), held 1.5 s, every 2 ms; primary through the delaying proxy.
Run from experiments/afr_r41_r45 with SNC_BUILD set. Args: DELAY_MS ROUNDS HOLD_S N.

| Build | Hello delay | Stray sources | Relinked within 10 s |
|---|---|---|---|
| cd9b73be | 200 ms | 1 | 4/4 |
| cd9b73be | 200 ms | 2 | 4/4 |
| cd9b73be | 200 ms | 3 | 4/4 |
| cd9b73be | 200 ms | 4 | 0/4 |
| cd9b73be | 200 ms | 8 | 0/4 |
| cd9b73be | 20 ms | 4 | 0/4 |
| 38b22487 (old head) | 200 ms | 1 | 0/4 |
| 38b22487 | 200 ms | 8 | 0/4 |

So the change helps against one to three flooding addresses and not against four or more, which is the
number of pending slots. Any host with an IPv6 /64, or a few machines, has that many.

Corrective direction (HYPOTHESIS, not built): do not rely on slot accounting alone. Options: accept only
from the configured primary address (or an allow list) on the replication port; authenticate the Hello
cheaply and make it the first bytes so eviction can prefer connections that have sent a valid prefix; or
evict by age past a short first-byte deadline (a stray that sent nothing for 50 ms goes first) instead
of by address count.

## Limits

Single runs, loopback only, IPv4 only. The code reads sockaddr_in; I did not check an IPv6 listen socket.
