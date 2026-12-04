# TB-ID result: R640 identity of the 36 Track B configurations (card `docs/r640/TB_IDENTITY.md`)

The raw output is on branch `r640-dc1-tbid`, commit 3670ab5, in `bench/results/dc1-trackb/tbid-r640/` (110 files:
`ID.json`, `ID.vm.json` and `ID.compare.txt` for each of the 36 configurations, `env.txt`, `dc1-tbid.log`). It was taken
on 2026-12-04 at 18:08 UTC on Ubuntu 24.04.5, kernel 6.8.0-149-generic, at main 24d73e8 (which contains freeze 833ef22).

## Result: PASS, 36 of 36
- FACT (`dc1-tbid.log`): `R640 identity: 36 of 36 ok`, `exit 0`; 36 lines `identity ok; compare with the VM ok`.
- FACT (checked again here, not taken from the log):
  - each `ID.vm.json` is byte-identical to the `identity` field of `qualification/ID.json` on main;
  - running `bench/identity.py compare` again on each pair gives exit 0 and output byte-identical to `ID.compare.txt`;
  - over all 36 pairs, the only differing fields are `commit` (36), `resp_bench sha256` (36) and `snc-restate sha256`
    (12), all in the permitted HOST set; every other field (660 lines) is `same`, including `c++`, every hashed
    harness file and `tuning.json`;
  - every R640 record has `dirty: false`, `config` equal to its file name and commit 24d73e8;
  - each PostgreSQL record's `config effective` equals its settings in `tuning.json`;
  - every pinned field present in a record equals `pins.json`, including `libpq5` and `libpq-dev` 19.0-2.pgdg24.04+1,
    PostgreSQL 18.7-1.pgdg24.04+5, restate-server 1.8.1 with the pinned sha256, restate-sdk 0.13.0 and rustc 1.97.0.

## Deviations from the card
1. Run as user `solo` in `/home/solo/SNC-server-OS`; the card then said `claude` and `/home/claude/snc-server-os`
   (recorded in `env.txt`). The cards now run from whichever checkout they are started in (PR #220).
2. `pkg-config` was missing, so the first step 4 built `resp_bench` without libpq and the card stopped. pkg-config was
   installed and step 4 rerun (recorded in `env.txt`). The cards now install and require it.
3. Not in `env.txt`: the checkout has no git user, so commit 3670ab5 was made with a one-off author
   `Claude <noreply@anthropic.com>`. The cards' commit steps now pass a lab author with `git -c`.

## Gaps
- INF: the step 4 `ldd` check that `resp_bench` links libpq is not in the evidence; it was seen in the session only.
  `resp_bench sha256` is a HOST field, so the evidence alone does not show the link. TB-1 does not use libpq; any PostgreSQL card
  must copy its `ldd` line into the evidence.
- Identity covers versions, hashes and effective settings. It does not test durability on the R640 (gate 3, `blktrace`).
