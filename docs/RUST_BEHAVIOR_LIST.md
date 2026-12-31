# C++ behaviors the Rust engine must match

The list is [`rust/parity/behaviors.tsv`](../rust/parity/behaviors.tsv): one row per C++ behavior, brought
up to date at main `a621e695`. It decides when Rust matches C++. A stage of [RUST_BUILD_PLAN.md](RUST_BUILD_PLAN.md) can close when each of
its rows runs on both engines with the same result, or cody has exempted it by name.

## Reading a row

| Column | Meaning |
|---|---|
| `id` | A stable name. The part before the first dot is the kind |
| `behavior` | What a caller, an operator or a disk can observe |
| `cpp` | Where the C++ does it |
| `contract` | The accepted contract, or `none` |
| `test` | A test file that names or covers the area, or `none`. It is **not** proof that the test checks this row |
| `rust` | `yes`, `partial` or `no`. Rows from before PR 744 are a first reading of the Rust source, not a test result. For the witness (PRs 740 and 756), the server's command line and admin port (PR 742) and its connections, lease blocks and commit (PRs 744, 747 and 749) both programs also got the same starts and requests. For PRs 744 and later, a new `yes` needs a test that shows the row; a number that was only read in both sources is `partial`. That includes one that `rust/tests/numbers.rs` finds in both |
| `stage` | Plan stage 0 to 5, `none` (no slice in the plan places it) or `exempt` |
| `gap` | Open ledger row on the same behavior |
| `anchor` | For hand rows: C++ text that must still exist |

Two kinds of row:

- **Script rows** (2,367) come from the source: flags and what each program starts with, the engine's settings with their
  defaults, each exit with its status and the text before it, the status codes and the waits in each function in order,
  wire and status values, limits, the fields of records and messages, signals, environment variables, files, requests,
  refusals, fatal errors, replies, STATUS and GAUGES fields, the rows of [SNC_GUARANTEES.md](SNC_GUARANTEES.md), and
  every other text in the source (`text.*`), so that a reply written in a new way still gets a row.
- **Hand rows** (376, `contract.*`) are rules that no script can see, such as order, timing and what survives a crash.
  Each is tied to a piece of C++ text.

A row is not a unit of work. Many are one text or one default, and one rule can have both a text row and a hand row.

## Keeping it true

CI runs `python3 rust/parity/extract.py`, and the job "behavior list" fails when the C++ gains or loses a behavior, when a
value or a text changes, when the anchor line of a hand row changes, or when a row has empty columns. The job prints
each row that needs work. The PR that changes the C++ also changes the table:

1. Run `rust/parity/extract.py --update`. It refreshes text and line numbers, adds new rows, and empties `rust` in each row
   whose text changed. The job stays red until the empty columns are filled.
2. Fill the empty columns as [Reading a row](#reading-a-row) says, with `no` in `rust` until Rust has the change, and
   remove rows whose behavior is gone.
3. If the change adds a rule that has no text of its own, add a `contract.*` row with an anchor. If it changes a rule,
   correct its row: the check sees only the anchor line.
4. Run `extract.py` again. Correct the counts on this page with `extract.py --count`, or leave them to the next PR of the
   list; the check does not read them.

Open Rust PRs do not edit the table. Each names the rows it completes and the test for each; the `rust` column is set
after they merge, once each claim was checked.

The check only compares texts, values and names in the source. It does not follow logic, so a C++ change that passes
it can still change behavior. The main things it does **not** see:

- a changed condition behind an unchanged text or status, such as a flag that accepts a larger number, or a refusal
  that is never reached any more;
- a plain number assigned to a field (such as a seed answer's `h.status = 3`), or inside a call, a comparison or an
  expression, unless it is a wait written with its unit such as `seconds(5)`
  (about 40 waits are plain milliseconds in a call), and a yes/no, 0 or 1 that a variable outside the settings starts with;
- bytes that code writes one by one instead of copying a struct, such as the manifest and the checkpoint parts;
- a new rule that has no text, value or anchor, and the code around an anchor line, such as an assignment that is
  dropped;
- a constant of a library, such as an OpenSSL error code;
- scripts: `tools/snc_certs.sh`, which makes the certificates, has no rows and works the same for either engine;
- a refusal's text when other statements, or a branch that prints nothing, stand between it and the return: it counts as
  log wording. Where a program's main function or an `exit` call ends the process, the last such text is still in an
  `exit` row;
- two refusals of an `if` and its `else` that share a `return` of anything but a number from 1, `false` or `nullptr`;
- an exit status given by name, such as `return EXIT_FAILURE`;
- a guarantee's status, evidence and contract columns: only its text is compared;
- wording that only goes to the log, the trace or a `debug:` line, and the names in `INTERNAL` in the script, which
  never leave the process. These are left out on purpose;
- spaces and line ends inside a text: any run of them counts as one space, and none at its end;
- texts with fewer than three letters or digits, such as the separators in the placement map and in replies. The
  one-letter roles are held by hand rows where the server writes them, not where another program or `--adopt-role`
  reads them.

For all of these the list depends on step 3, the author and the reviewer.

## Count

| Stage | Rows | Rust yes | Partial | No |
|---|---|---|---|---|
| 0 | 134 | 63 | 57 | 14 |
| 1 | 249 | 160 | 64 | 25 |
| 2 | 148 | 99 | 39 | 10 |
| 3 | 411 | 327 | 70 | 14 |
| 4 | 805 | 598 | 170 | 37 |
| 5 | 488 | 4 | 8 | 476 |
| No slice in the plan | 439 | 26 | 9 | 404 |
| Exempt | 69 | 0 | 12 | 57 |
| **Total** | **2,743** | **1,277** | **429** | **1,037** |

The stage of each row was assigned by rule and by eye.

## What the plan does not place

| Area | Rows |
|---|---|
| The slot-move driver in `tools/migrate.h`, which only `snc_ctl` runs | 114 |
| Server and witness: test and debug hooks (the C++ process tests need them), prints, reports and small options | 92 |
| In-process use: `Engine`, type registration, page and runtime options | 82 |
| `snc_ctl`: its commands, output and exit statuses. The plan names only "`snc_ctl` support" | 101 |
| The C++ client libraries | 47 |

16 of the exempt rows are the `legacy` switches of RB-4: `--admission`, `--ckpt-io` and `SNC_CKPT_IO`, with their
settings, value texts and refusals. Seastar has no rows.

The other 53 are rows of Stage 3 that cody exempted on 2026-12-30, by name: 41 of the 42 in section 3.2 of
[`RUST_STAGE3_RESULT.md`](RUST_STAGE3_RESULT.md) (`layout.account.SeqArgs` is open in Stage 5), and the 12 of its section
3.4 that wait for no later stage.

These could be exempted, but **nothing here is exempt until cody names it**: `snc_ctl` and its move driver (the C++
program could keep serving a Rust node, since the admin text is the same), the in-process C++ API, the C++ client
libraries, and the periodic report prints.

## Known C++ defect, not to be matched

`contract.runtime.stop.known-defect`: a clean stop can hang, because a shard may stop while requests from another shard
are still on their way to it, and the other shard then waits forever. `test_request_order` hung this way in the coverage
build, and once in 122 runs of a normal build at the same place.

Candidate, read in the code and not confirmed: `--rejoin` renames the data directory, and `--control` writes the node and
placement files, before the server holds the directory lock. A process that still runs on that directory would not be
protected from it.

## C++ code that no test reaches

Measured at `bc512a9`: the whole ctest suite with the TLS variants, 143 runs, on a clang source-coverage build. Clang was
used instead of gcov because many tests kill the programs, and gcov loses the counts of a killed process.

"By any test" counts everything. "Through the programs" counts only what ran inside `snc_server`, `snc_witness` and
`snc_ctl`. **The difference, 1,928 lines, is code that only in-process C++ tests reach.** Those tests cannot run on Rust,
so it needs tests that both engines can run. 535 of these lines are the C++ client libraries.

| Area | Lines | Not reached by any test | Not reached through the programs | Branches | Not taken by any test | Not taken through the programs |
|---|---|---|---|---|---|---|
| Client protocol | 439 | 6 | 57 | 236 | 31 | 55 |
| Client libraries | 601 | 66 | 601 | 416 | 101 | 416 |
| Execution, sessions, index | 4,153 | 201 | 686 | 2,870 | 410 | 816 |
| Account type | 346 | 2 | 35 | 122 | 33 | 52 |
| Storage and recovery | 1,445 | 84 | 218 | 982 | 172 | 346 |
| Engine start, checkpoint, promotion | 2,266 | 89 | 301 | 1,508 | 235 | 409 |
| Runtime and memory | 737 | 53 | 125 | 422 | 79 | 154 |
| Replication and seeding | 1,225 | 105 | 164 | 808 | 168 | 230 |
| Node links and cluster map | 1,239 | 78 | 218 | 856 | 156 | 262 |
| TLS | 703 | 29 | 35 | 466 | 77 | 96 |
| Server program and admin port | 2,720 | 327 | 405 | 2,234 | 451 | 533 |
| Witness | 1,353 | 112 | 112 | 1,028 | 174 | 174 |
| Slot-move driver and control plane client | 1,092 | 128 | 208 | 772 | 195 | 253 |
| `snc_ctl` | 358 | 21 | 21 | 346 | 63 | 63 |
| Other headers | 595 | 37 | 80 | 444 | 92 | 141 |
| **Total** | **19,272** | **1,338 (7%)** | **3,266 (17%)** | **13,510** | **2,437 (18%)** | **4,000 (30%)** |

Of the 943 refusal, fatal error, reply, print and hand rows that the list had at `bc512a9`, 154 were never triggered.
The rows added since, mostly texts and defaults, were not measured. The 154 are listed in
[`rust/parity/never_triggered.tsv`](../rust/parity/never_triggered.tsv). The largest groups are in the
server program (44), the witness (18), `shard.cpp` (16) and `storage.cpp` (15). For these the C++ gives no test to share, so each needs a new one or an exemption by name.

Limits of the measurement:

- The coverage build is slower, so some timed tests fail on it. `test_s1`, `test_baseline_move`,
  `test_port_auth_admin` and `test_restart_yield` failed there, also when rerun, and passed on a normal build. For
  `test_restart_yield` the cases after the failed one were run separately, so they are counted.
- `test_lab_witness_guard` failed on both builds in this container (its load did not finish in time); the cause is not
  known. `test_pilot` needs the full git history, which this checkout lacks. It runs no engine code.
- `test_request_order` hung at its last case (the defect above), so that case is not counted.
- The jobs outside ctest are not counted: the power-loss jobs, the benchmarks and the R640 runs.
- Reached is not checked: a line can run without any test looking at its result.
- `never_triggered.tsv` is a snapshot of ids and places. CI does not keep it current.
