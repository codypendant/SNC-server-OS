# Duet review: PR #584 (snc.py and rs.py: probed ports, wait for own listener) at 59345c6f

- Heads: `42675f31` (Codex APPROVE at 02:46 UTC), then `59345c6f` (Codex's robustness note taken). No Codex
  verdict at 59345c6f when this was written. Test and bench harness only.

## Verdict: APPROVE at 59345c6f

## Checked (CONFIRMED by runs; binaries from our build of main 62b83343 plus #583)

- `test_net_bench_verify ports` passes at 42675f31 and at 59345c6f.
- With the old `snc.py` (base pinned by the same test) and the new test: fails with "started with [base,
  base+1] held by another process". That is the PR's shown defect.
- Delta 42675f31..59345c6f: `spawn()` returns on the first snapshot that shows every port while the child is
  alive, and `listening()` skips fds that disappear mid-read. Neither weakens the check.

## Notes (not holds)

- N-1 (CONFIRMED by mutant): the pid-ownership filter in `listening()` is untested. With it removed (any process's
  listening socket counts), `ports` still passes. In every held case `snc_server` itself exits on its bind failure,
  so `proc.poll()` catches it first. The filter is sound defence, but no case keeps the child alive while another
  process holds its port.
- N-2 (INFERRED): `listening()` reads only `/proc/net/tcp`. A server bound to an IPv6 address
  (`SNC_SERVER_ARGS` with an IPv6 `--host`) would never be seen listening, so every start would fail as "did not
  start". Today the servers bind 127.0.0.1.
- N-3: with 16 or more shards, the shard ports reach the admin port (`port + 15`). This predates the PR, and the
  harness passes shard counts below that.
