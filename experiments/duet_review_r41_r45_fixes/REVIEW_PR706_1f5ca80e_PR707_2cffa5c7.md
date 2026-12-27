# Duet review: PR 706 at `1f5ca80e` (S1, OPEN sessions) and PR 707 at `2cffa5c7` (S2 docs, stacked)

- Heads rechecked. Codex: HOLD on both (03:33 UTC).
- Verdict: **HOLD** on both, with Codex. No double apply found; the holds are on the SE-4 promise and wire framing.
- Owner quote checked in the SNC OS chat: cody, 2026-12-27 02:10:01 UTC, "Yes to all 5." Matches the decision record.

## Ran (Release build of 706)
- ctest, the 24 suites touching sessions, net, replication, transfer, admission, intake, cluster, migrate, system
  objects, retry, readiness and port auth: 24/24 pass (port auth needed `OPENSSL35` pointed at our OpenSSL; first run
  failed only for the missing binary path).
- `session_open.py`: step +7200 TTL 3600 replayed 2/2; step +7200 TTL 2 `E_SESSION_EXPIRED` 2/2; skew +7200 TTL
  3600 replayed 2/2; skew +7200 TTL 2 expired 1/1; pending (5 deposits across a SIGKILL failover) 2/2, each applied
  once. All as the PR says.
- Duet probes (`probes/session_open_706/attack.py`): a deposit naming the account's own ID as its session: 20, nothing
  run; seq 0: E_BAD_ARGS, nothing run; the same deposit under a second session runs again (expected: only the client
  rule SE-5 prevents that). OPEN with the sequenced flag, a prefix and a payload: answered OK with a new session
  (confirms Codex's framing point).
- Not run: `legacy_session.py` (needs the old build 454b910b); the PR's mutants.

## Read
- `shard.cpp`: every replay check refuses a missing session (`E_SESSION_EXPIRED`) or seq 0 before running;
  `record_session` is only reached on the same paths, after the check, so its no-create assumption holds.
- `client.cpp`: requests wait behind OPEN in order and are patched with the ID; an expired answer resets the session
  only if it names the current one; older-session requests are resent with their old ID and refused, never moved to
  the new session.
- Agree with Codex on 706: `serving_since` is set before `start_()`, so a recovery longer than one TTL eats the grace
  and the recovery checkpoint can expire sessions; whole-second sampling can shorten a short TTL. Liveness only (a
  retry refused in doubt), but SE-4 promises one TTL from serving as primary.
- Agree with Codex on 707: reads take sequence numbers in `Client::send`, so mutation sequences have gaps;
  RETRIES.md should say so.

## Notes
- N-1 (707 wording): G-22 is marked HOLDS, but a DELETE with the sequenced flag ignores the session (code: "Deletes
  are never sequenced") and runs even with a session never opened (probe (a) reached the account's delete check).
  No double effect is possible since IDs are never reused, so not a safety gap; G-22's text should exclude deletes.
