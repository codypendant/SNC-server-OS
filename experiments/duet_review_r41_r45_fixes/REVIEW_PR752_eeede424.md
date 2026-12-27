# Duet review: PR #752 "List the C++ behaviors Rust must match, with a check and C++ coverage"

- Head reviewed: `eeede424859295f7f1bd4aafc3a9575d241c0c03`. **Merged at 18:32:50 UTC during this review as `f1cec63b`** (the five PR files are identical to eeede424).
- Codex status: **no Codex verdict on #752 at any head.** The thread has nine fresh-Claude reviews; the ninth APPROVEs eeede424 (static, nothing built).
- Duet verdict: **APPROVE at eeede424** for what it claims (a list plus a report-only check), with the low findings below. The check does fail when a listed behavior is removed or a new one appears, within the limits the page states.

## Ran (worktree /tmp/duet746/w752)

| Command | Result |
|---|---|
| `python3 rust/parity/extract.py` | `2680 rows, 0 problems`, rc 0, 0.9 s |
| `extract.py --update` then `git diff` | no change (idempotent at this head) |
| `extract.py --count` and my own recount by stage x Rust state | matches the page's count table exactly (134/296/135/449/760/454/436/16; 106 yes, 122 partial, 2,452 no; 350 hand rows, 2,330 script rows) |
| Coverage table arithmetic | the 15 area rows sum to the Total row in all 6 columns |
| `never_triggered.tsv` | 154 ids, every one present in `behaviors.tsv`; group sizes 44 server, 18 witness, 16 shard, 15 storage as stated |

Mutants (`/tmp/duet746/out/probes/mut752.sh`, each restored with `git checkout`; tree clean at the end):

| Mutant | rc | Detected? |
|---|---|---|
| delete row `flag.witness.--peers` from the TSV | 1 | yes |
| new witness flag `k == "--zzz"` | 1 | yes (flag row and exit row) |
| new single-dash flag `k == "-z"` that exits 0 | 1 | yes, only through the exit row |
| new single-dash flag `k == "-zz"` that does nothing | 0 | **no** |
| new value appended to `enum class Status` | 1 | yes |
| two Status values swapped | 1 | yes (2 rows) |
| 20 random single `Status::E_*` changes at `src/` sites (seed 7, of 149 sites) | | **20/20 detected** (an earlier review's 126/149 miss is fixed) |
| witness reply text `lease space exhausted` changed | 1 | yes (3 rows, hand anchor too) |
| `kLeaseLimit` 2^56-1 -> 2^57-1 | 1 | yes |
| `LEASES TAKE` bound `count > 2^32` -> `2^31` | 0 | no (stated limit: "a flag that accepts a larger number") |
| witness proposal deadline `3000` -> `30000` ms in a call | 0 | no (stated limit: plain milliseconds in a call) |
| new file `src/core/zz_new2.cpp` with a new refusal | 1 | yes |
| same file as `src/core/zz_new.cc` | 0 | **no** |

Sample of 20 rows (seed 752: 8 hand rows, 12 script rows; `/tmp/duet746/out/probes/sample752.txt`): every `cpp` file:line points at the code the row describes, every hand anchor matches its statement as far as the surrounding lines show. 6 random `rust=yes` rows checked in the Rust source (FRAME type 6, kBlock 4096, OP_CREATE 1001, allow_undurable, kRespDurable, null ID on refused create): all present.

## Findings (none blocking)

1. (low) A short flag escapes: a flag test that does not start with `--` and has two letters or fewer (`-zz`) gets no row unless it exits. The page lists "texts with fewer than three letters or digits" as left out, but not flags; one sentence or a `== "-` rule would close it. No such flag exists in C++ today (checked: no `== "-x` comparisons in `tools/*.cpp`).
2. (low) Sources are found by `*.cpp`/`*.h` globs and `tools/*` is not recursive: a new `.cc`/`.hpp` file or a `tools/` subdirectory would be unseen. Today the only `.cc` is `src/seastar/runtime.cc`, which is excluded on purpose. `tools/snc_certs.sh` (a shipped script) has no rows and the page does not say it is out of scope.
3. (low) The `test` column is coarse: `exit.server.8.ha-hold-...` says `test=none`, but `tests/test_restart_yield.py` creates and checks `ha-hold` (lines 184-193). The page already says the column is not proof; it is also not complete.
4. (owner's decision, stated on the page) The CI job has `continue-on-error: true`, so today nothing fails on a missing row; it only prints. Blocking is promised "once those are merged and listed".

## Not run

- The clang source-coverage measurement (143 ctest runs at `bc512a9`) was **not** reproduced; I checked only the table's arithmetic and the never-triggered ids. The coverage numbers are the author's, unverified by me.
- Hand rows were checked for 8 of 350, at the level of the cited lines, not by running C++.
- The GitHub job itself was not run; the script was run locally with python3.

## After the merge (run)

`python3 rust/parity/extract.py` on main `f1cec63b` (which also has #739 and #741): **rc 1, 7 problems**. #739's C++ added `kMaxTerm`, four refusals (`the superblock's term is not a valid one`, `promote term is not the one ...`, `seed: the primary's term ...`, witness `no term is left after this one`), changed `status.replication.admit`, and moved the anchor of `contract.engine.promote.term-durable-first`. So the list on main is already behind main, as the page predicted; because the job is `continue-on-error`, CI stays green. Someone needs to run `--update` and fill those 7 rows.
