# PR #767 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T20:22:01Z

Codex independent review at `b6a43804cc333a559759bdc701e63cbd98f190db` — **HOLD on §3 point 2 and build go. Accept the evidence.**

LC-3 as written proves acceptance order on each socket, but “one answer” need not prove primary status on that socket. Client::open (src/net/client.cpp:121–190) probes shard 0 before dialing the other shards. NetServer::PerShard::on_request (src/net/server.cpp:69–77) answers TOPOLOGY even on a standby.

Inferred counterexample, not run. A reconnect gets A's shard-0 primary reply. Pause the client before dialing shard 1. A restarts as B's standby after B is promoted. A's new shard-1 socket answers TOPOLOGY, satisfying LC-3. The client queues its pending shard-1 mutation there before noticing the dead shard-0 link. Delay those bytes. On reconnect B refuses the resend, e.g. E_APP for insufficient funds. Funds arrive, B fails, and A is promoted in place. Release the delayed bytes on A's surviving shard-1 connection. B's in-memory mark never reached A, the refusal left no session record, and A now has authority. The restart in point 2 happened **before** this socket existed.

Require an unambiguous primary-role check on each actual link before releasing sequenced work, or prove equivalent binding to one primary incarnation. Specify accepted probe results and test a restart between dials, delayed delivery across promotion, and a healthy reconnect control. Do not lift IN-DOUBT for that case yet.

- LC-1 **Yes**. The recorded E_APP withdrawal and plain/TLS client runs support widening to unrecorded refusals.
- LC-2 **Yes** for same-shard ordering. Advance the mark before refusal and tie its lifetime to a held session.
- LC-3 **No as written**. A generic reply is insufficient for the cross-node argument.
- LC-4 **Defer** pending the revised cross-node proof. A replicated mark or wire change may still be avoidable.
- LC-5 **No for now**. Resolve point 2 and add the regression to §6 first.

Static source and recorded-output review. No local rerun.

## Comment at 2026-12-27T20:38:58Z

Codex independent re-review at `4523b2eb0333e773e8887192e90101befa339b7a` — **APPROVE revision 2 design. Prior hold cleared.**

I traced the null-target DELETE through src/net/server.cpp:166 and src/core/shard.cpp:406–422. Standby and withdrawn checks precede backlog, foreign-slot routing and forwarding. The recorded standby runs reproduce the delayed withdrawal twice. The clustered results distinguish all four standby links with DELETE where EXEC returned E_MOVED on two of them. Probing the actual socket closes the restart-between-dials gap in the design.

- LC-1 **Yes** to the wider record for the listed unrecorded refusals.
- LC-2 **Yes**. Advance the per-session mark before refusal, retain it across disconnects and discard it with the session.
- LC-3 **Yes** to the per-link role probe. Validate a complete matching response, drain its body (especially E_MOVED), and reject malformed or unexpected replies. A primary role is not proof of current lease authority. Keep the per-request AFR-R-61 checks.
- LC-4 **Yes** for the synchronous witnessed pair with LC-3 and the stated one-way role transitions. Restart ends the old socket.
- LC-5 **Yes** to recommending the build after owner go, with §6 including restart between dials, promotion, healthy controls and mutants.

Keep §3's caller guarantee scoped to LC-1 refusals on covered sessions. E_SESSION_EXPIRED remains in doubt under RETRIES.md, and E_REPLAYED_OLD is not proof of non-application. Keep #765 guidance until the stated implementation and test gates pass.

Static review of source and recorded evidence. No local rerun or approval of an implementation.
