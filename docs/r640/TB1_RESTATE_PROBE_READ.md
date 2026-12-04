# R640 card TB-1: Restate's settlement probe read under the B2 workload

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS (every block starts with
`cd "$(git rev-parse --show-toplevel)"`, so the path and the user are whatever that checkout uses). Run exactly these steps, in order, and nothing else. Run every block with the Bash
timeout set to 600000 ms. Do not tune Restate, change any flag, or run any other benchmark. If a step fails, stop and
report the output.

**Before.** Run this card only after card TB-ID (`docs/r640/TB_IDENTITY.md`) reported 36 of 36 ok. It did on
2026-12-04 (`bench/results/dc1-trackb/TBID_RESULT.md`).

**Why.** Restate's settlement probe (`docs/DIRECTION_COMPARISON_PLAN.md` 4.1) reads the target account with a call to
the Acct object's shared `get` handler through the ingress (`bench/results/dc1-trackb/FREEZE_PROPOSAL.md`). Durability is
checked on the GitHub VMs only: there the mark check reads the recovered image before the Restate service runs, so no
credit can be delivered again first, and fails if any balance a probe read returned before the mark is missing. This
card checks the same read under the approved B2 workload: 1M accounts, all transfers, probes on 0.2% of operations, SLO
10 ms, grace 1 ms, and the window rule of `CRITERIA.md`. Each probe read's value is checked against every probe credit
sent before it; a missing, empty or non-numeric reply is an error and a miss, and so is a probe skipped for want of an
account. `--verify` runs the conservation check at the end. The numbers are not comparative results.

**Points.** 2,500 ops/s for 600 s and 5,000 ops/s for 300 s, which give 3,000 probes each (n_min) on
average. The count is random, so a point can fall a little short; the summary reports it against n_min. Restate runs with tuning
configuration RS-01 of `bench/results/dc1-trackb/tuning.json` (64 ingress connections per client thread, 24 partitions,
2 GiB RocksDB memory), the first in the list, fixed before any R640 number.

**Writes.** The only writes are a scratch directory `/srv/snc-data/dc1-tb1`, kept for review, plus the results
directory in the repo. Do not touch the old VMFS HDD or any other device.

## 1. Update and check nothing is running
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main && git pull --ff-only \
  && git log --oneline -1 && grep -q "B2 workload" docs/r640/TB1_RESTATE_PROBE_READ.md && echo "card current"
git remote get-url origin; test -O .git && echo "checkout owned by $(id -un)"; command -v pkg-config || echo "NO pkg-config"
findmnt /srv/snc-data
pgrep -af '[s]nc_server|[n]et_bench|[r]esp_bench|[r]estate|[p]ostgres|[f]io( |$)' || echo "nothing running"
for p in 18080 19070 15122 19080; do (echo > /dev/tcp/127.0.0.1/$p) 2>/dev/null && echo "port $p IN USE"; done; echo ports checked
```
The brackets in the patterns keep `pgrep -f` from matching the shell that runs it.
Stop and report if `git status` lists any change, the remote is not codypendant/SNC-server-OS, the checkout is not
owned by this user, `pkg-config` is missing (TB-ID installs it), the checkout or pull fails, `card current` is missing,
`/srv/snc-data` is not a mounted device, anything is running, or any port is in use.

## 2. Rust toolchain (user-local, only if missing)
Restate's service is built from `bench/restate` with Rust 1.97.0, the version pinned in `rust-toolchain.toml`. If
`~/.cargo/bin/cargo` does not exist, install rustup into the home directory. This uses no sudo and changes nothing
system-wide or in your shell profile:
```bash
test -x ~/.cargo/bin/cargo || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none --no-modify-path
~/.cargo/bin/rustup --version
```

## 3. Build (Restate 1.8.1 is checked by sha256 in build.sh)
```bash
cd "$(git rev-parse --show-toplevel)"
bench/restate/build.sh && bench/restate/bin/restate-server --version
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build -j 8 --target resp_bench && ls -l build/resp_bench bench/restate/target/release/snc-restate
```

## 4. Start both points, detached (about 25 minutes plus account creation)
`bench/restate/tb1_run.sh` runs the identity check for RS-01, then 2,500 and then 5,000 ops/s, with Restate and its
service on the 8 PILOT-L server cores and resp_bench on the client cores. It fails closed: the first failed identity
check, load, conservation check or drain stops it, `status.txt` ends with `INCOMPLETE` and why, and it exits with the
load's status. It refuses an earlier `status.txt` or scratch directory and leaves them as they are, and it writes the
identity output and `env.txt` to `$OUT`. Only when both points pass does `status.txt` end with `COMPLETE`. It keeps every log and never deletes
the scratch data. It runs detached, so it survives this shell.
```bash
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/tb1-r640-restate-read
if test -e "$OUT/status.txt" || test -e /srv/snc-data/dc1-tb1; then echo "EARLIER RESULTS EXIST, stop"; else
  setsid nohup bench/restate/tb1_run.sh "$OUT" /srv/snc-data/dc1-tb1 > /srv/snc-data/dc1-tb1.run.log 2>&1 < /dev/null &
fi
sleep 10; cat "$OUT/status.txt" 2>/dev/null; pgrep -af '[r]estate-server|[r]esp_bench' | cut -c1-120
```
Stop and report if `status.txt` already shows `INCOMPLETE`.

Check progress every 10 minutes with this block until `status.txt` ends with a `runner exit` line:
```bash
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/tb1-r640-restate-read
date -u; cat "$OUT/status.txt" 2>/dev/null; tail -c 300 /srv/snc-data/dc1-tb1.run.log; pgrep -af '[r]esp_bench' | cut -c1-80
```

## 5. Summary
```bash
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/tb1-r640-restate-read; cat "$OUT/status.txt"
grep -q '^COMPLETE$' "$OUT/status.txt" && echo "TB-1 COMPLETE" || echo "TB-1 INCOMPLETE"
for R in 2500 5000; do test -e "$OUT/load-$R.txt" || continue; echo "== $R"
  grep -E '^load:|ops/s|errors|probe|transfer latency|drained|scheduled|verify' "$OUT/load-$R.txt"
  grep -oE 'probed [0-9]+' "$OUT/load-$R.txt" | awk '{print ($2 >= 3000 ? "n_min met" : "BELOW n_min"), $2}'; done
```

## 6. Make sure nothing runs, keep the evidence, and report
The scratch data in `/srv/snc-data/dc1-tb1` (ack logs and Restate's data) stays until cody has reviewed the results.
```bash
if pgrep -af '[r]estate-server|[s]nc-restate|[r]esp_bench|[t]b1_run.sh'; then
  echo "LEFT RUNNING, killing"; pkill -f '[r]estate-server|[s]nc-restate|[r]esp_bench|[t]b1_run.sh'; sleep 5
fi
pgrep -af '[r]estate-server|[s]nc-restate|[r]esp_bench' || echo "nothing running"; du -sh /srv/snc-data/dc1-tb1
cd "$(git rev-parse --show-toplevel)" && cp /srv/snc-data/dc1-tb1.run.log bench/results/dc1-trackb/tb1-r640-restate-read/run.log
git checkout -b r640-dc1-tb1 && git add bench/results/dc1-trackb/tb1-r640-restate-read \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
  commit -m "dc1 TB-1: R640 Restate settlement probe read under the B2 workload" && git push -u origin r640-dc1-tb1
git checkout main
```
The `-c` options give the commit an author when the checkout has no git user set; they change no git config.
Report to cody:
- `TB-1 COMPLETE` or `TB-1 INCOMPLETE`, and `status.txt`;
- the full step-5 output;
- whether anything was left running, and the size of `/srv/snc-data/dc1-tb1`;
- whether the push worked.

Do not interpret the numbers. Do not delete `/srv/snc-data/dc1-tb1`.
