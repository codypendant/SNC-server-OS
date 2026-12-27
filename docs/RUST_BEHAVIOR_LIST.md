# C++ behaviors the Rust engine must match

The list is [`rust/parity/behaviors.tsv`](../rust/parity/behaviors.tsv): one row per C++ behavior, made at main
`bc512a9`. It decides when Rust matches C++. A stage of [RUST_BUILD_PLAN.md](RUST_BUILD_PLAN.md) can close when each of
its rows runs on both engines with the same result, or cody has exempted it by name.

## Reading a row

| Column | Meaning |
|---|---|
| `id` | A stable name. The part before the first dot is the kind |
| `behavior` | What a caller, an operator or a disk can observe |
| `cpp` | Where the C++ does it |
| `contract` | The accepted contract, or `none` |
| `test` | A test file that names or covers the area, or `none`. It is **not** proof that the test checks this row |
| `rust` | `yes`, `partial` or `no`: a first reading of the Rust source, not a test result |
| `stage` | Plan stage 0 to 5, `none` (no slice in the plan places it) or `exempt` |
| `gap` | Open ledger row on the same behavior |
| `anchor` | For hand rows: C++ text that must still exist |

Two kinds of row:

- **Script rows** (1,458) come from the source: flags, exit statuses, wire and status values, limits, record sizes,
  environment variables, files, requests, refusals, fatal errors, replies, STATUS and GAUGES fields, and the rows of
  [SNC_GUARANTEES.md](SNC_GUARANTEES.md).
- **Hand rows** (289, `contract.*`) are rules that no script can see, such as order, timing and what survives a crash.
  Each is tied to a piece of C++ text.

A row is not a unit of work. Many are one status text, and one rule can have both a text row and a hand row.

## Keeping it true

CI runs `python3 rust/parity/extract.py`. **For now it only reports**: the job prints the rows that need work and
passes, so that the C++ PRs already in review keep their approvals. It becomes blocking once those are merged and
listed. The script itself exits 1 when the C++ gains or loses a behavior, when a value or a text
changes, when the code behind a hand row changes, or when a row has empty columns. After a C++ change:

1. Run `rust/parity/extract.py --update`. It refreshes text and line numbers and adds new rows.
2. Fill the empty columns of the new rows, and remove rows whose behavior is gone.
3. If the change adds a rule that has no text of its own, add a `contract.*` row with an anchor.

The check cannot see a new rule without a text, a value or an anchor. Step 3 depends on the author and the reviewer.

## Count

| Stage | Rows | Rust yes | Partial | No |
|---|---|---|---|---|
| 0 | 113 | 36 | 45 | 32 |
| 1 | 184 | 64 | 29 | 91 |
| 2 | 110 | 0 | 10 | 100 |
| 3 | 329 | 0 | 2 | 327 |
| 4 | 489 | 0 | 0 | 489 |
| 5 | 296 | 0 | 0 | 296 |
| No slice in the plan | 223 | 0 | 0 | 223 |
| Exempt | 3 | 0 | 0 | 3 |
| **Total** | **1,747** | **100** | **86** | **1,561** |

The stage of each row was assigned by rule and by eye.

## What the plan does not place

| Area | Rows |
|---|---|
| `snc_ctl`: its commands, output and exit statuses. The plan names only "`snc_ctl` support" | 61 |
| The slot-move driver in `tools/migrate.h`, which only `snc_ctl` runs | 45 |
| Test and debug hooks of the server and the witness. The C++ process tests need them | 37 |
| In-process use: `Engine`, type registration, page and runtime options | about 45 |
| Server and witness prints, reports and small options | about 25 |
| The C++ client libraries | 10 |

The exempt rows are the `legacy` switches of RB-4: `--admission`, `--ckpt-io` and `SNC_CKPT_IO`. Seastar has no rows.

These could be exempted, but **nothing here is exempt until cody names it**: `snc_ctl` and its move driver (the C++
program could keep serving a Rust node, since the admin text is the same), the in-process C++ API, the C++ client
libraries, and the periodic report prints.

