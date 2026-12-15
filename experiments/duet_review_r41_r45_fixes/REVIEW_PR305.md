# Duet review: PR #305 at 6d3f3e65 (migration driver: copying stop with fewer than two objects)

Verdict: APPROVE at 6d3f3e652103b0be104965579d2d7104e361d624. Single runs, loopback, Release, Linux.

## The change (read)

tools/migrate.h step_prepared: the "copying" stop hook fires only when the copy-ahead loop crosses
send.size()/2. With 0 objects the loop never runs, and with 1 object send.size()/2 is 0 so `at < 0`
never holds; either way the stop was silently skipped. The new line fires it after the loop when
send.size() < 2. For n >= 2 the midpoint check is unchanged (n = 2 and 3 fire at at = 0). `send` counts
objects with payload, so a slot whose live_count is 2 with one payload-less object also takes the new path.
This is a test hook (stop_at), not a production path.

## Checks

- ctest test_fail_closed (all scenarios, includes the new copying_small): pass, 235 s.
- Control on a build without the fix (#299 head 20a56e57, migrate.h unchanged): copying_small fails;
  `move --stop-after copying` on the 0-object slot runs the whole move to DONE.
- Extra Duet scenario duet_small (probes/pr305_test_fail_closed_with_duet_small.py = the PR's test file
  plus one scenario; run `PYTHONPATH=<wt>/tests python3 <file> <build> duet_small`):

| Build | Slot objects | Stop | Source serving at stop | Abort | Source after abort | Later full move |
|---|---|---|---|---|---|---|
| 6d3f3e65 | 0 | STOPPED copying | 1 | ABORTED | serving 1, live 0, digest same | DONE, destination serves 0 objects |
| 6d3f3e65 | 1 | STOPPED copying | 1 | ABORTED | serving 1, live 1, digest same | DONE, destination serves 1 object |
| 20a56e57 (no fix) | 0 / 1 | not honored: DONE | 0 | NONE (nothing to abort) | moved | (already moved) |

## Limits

With 1 object the stop fires after that object is staged, not halfway; that matches the n <= chunk case
for larger slots and is fine for a test hook. I did not run sanitizers.
