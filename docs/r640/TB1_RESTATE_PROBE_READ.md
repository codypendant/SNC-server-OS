# R640 card TB-1: Restate's settlement probe read under the B2 workload

For Claude Code on the R640. Run exactly these steps, in order, and nothing else. Run every block with the Bash
timeout set to 600000 ms. Do not tune Restate, change any flag, or run any other benchmark. If a step fails, stop and
report the output.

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

**Writes.** The only writes are a scratch directory `/srv/snc-data/dc1-tb1`, deleted in step 6, plus the results
directory in the repo. Do not touch the old VMFS HDD or any other device.

## 1. Update and check nothing is running
```bash
cd /home/claude/snc-server-os && git status --short && git fetch origin && git checkout main && git pull --ff-only \
  && git log --oneline -1 && grep -q "B2 workload" docs/r640/TB1_RESTATE_PROBE_READ.md && echo "card current"
findmnt /srv/snc-data
pgrep -af '[s]nc_server|[n]et_bench|[r]esp_bench|[r]estate|[p]ostgres|[f]io( |$)' || echo "nothing running"
for p in 18080 19070 15122 19080; do (echo > /dev/tcp/127.0.0.1/$p) 2>/dev/null && echo "port $p IN USE"; done; echo ports checked
```
The brackets in the patterns keep `pgrep -f` from matching the shell that runs it.
Stop and report if `git status` lists any change, the checkout or pull fails, `card current` is missing,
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
cd /home/claude/snc-server-os
bench/restate/build.sh && bench/restate/bin/restate-server --version
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build -j 8 --target resp_bench && ls -l build/resp_bench bench/restate/target/release/snc-restate
```

## 4. Start both points, detached (about 25 minutes plus account creation)
Restate and its service run on the 8 PILOT-L server cores and resp_bench on the client cores. Each point gets a fresh
data directory. The runs are detached, so they survive this shell.
```bash
cd /home/claude/snc-server-os; OUT=bench/results/dc1-trackb/tb1-r640-restate-read; mkdir -p "$OUT" /srv/snc-data/dc1-tb1
{ date -u; uname -r; git log --oneline -1; } > "$OUT/env.txt"
export RESTATE_DEFAULT_NUM_PARTITIONS=24 RESTATE_ROCKSDB_TOTAL_MEMORY_SIZE=2GiB
python3 bench/identity.py restate bench/restate > "$OUT/identity.json" || { echo "IDENTITY DIFFERS, stop"; exit 1; }
cat > /srv/snc-data/dc1-tb1/run.sh <<'RUN'
cd /home/claude/snc-server-os; OUT=bench/results/dc1-trackb/tb1-r640-restate-read
ulimit -n 65536 || { echo "ulimit failed" >> "$OUT/exits.txt"; echo done >> "$OUT/exits.txt"; exit 1; }
for P in 2500:600 5000:300; do
  R=${P%:*}; T=${P#*:}
  export RESTATE_DEFAULT_NUM_PARTITIONS=24 RESTATE_ROCKSDB_TOTAL_MEMORY_SIZE=2GiB
  export DLW_MNT=/srv/snc-data/dc1-tb1/r$R/mnt; mkdir -p "$DLW_MNT"
  taskset -c 2,4,6,8,10,12,14,16 python3 bench/durability/restate.py load bench/restate build/resp_bench \
    /srv/snc-data/dc1-tb1/r$R/acks --cpus 18,20,22,24,26,28,30,32 --threads 8 --conns 64 --depth 1024 \
    --objects 1000000 --rate $R --warmup 10 --seconds $T --drain-s 10 --transfer 100 --start-balance 1000000000000 --verify \
    --probe-pct 0.2 --probe-slo-us 10000 --probe-grace-us 1000 --probe-accounts 1024 > "$OUT/load-$R.txt" 2>&1
  echo "rate $R exit $?" >> "$OUT/exits.txt"
  cp /srv/snc-data/dc1-tb1/r$R/server.log "$OUT/server-$R.log"
done
echo done >> "$OUT/exits.txt"
RUN
rm -f "$OUT/exits.txt"; setsid nohup bash /srv/snc-data/dc1-tb1/run.sh > /srv/snc-data/dc1-tb1/run.log 2>&1 < /dev/null &
sleep 5; pgrep -af '[r]estate-server|[r]esp_bench' | cut -c1-120
```

Check progress every 10 minutes with this block until `exits.txt` ends with `done`:
```bash
cd /home/claude/snc-server-os; OUT=bench/results/dc1-trackb/tb1-r640-restate-read
date -u; cat "$OUT/exits.txt" 2>/dev/null; tail -c 300 /srv/snc-data/dc1-tb1/run.log; pgrep -af '[r]esp_bench' | cut -c1-80
```

## 5. Summary
```bash
cd /home/claude/snc-server-os; OUT=bench/results/dc1-trackb/tb1-r640-restate-read; cat "$OUT/exits.txt"
for R in 2500 5000; do echo "== $R"; grep -E '^load:|ops/s|errors|probe|transfer latency|drained|scheduled|verify' "$OUT/load-$R.txt"
  grep -oE 'probed [0-9]+' "$OUT/load-$R.txt" | awk '{print ($2 >= 3000 ? "n_min met" : "BELOW n_min"), $2}'; done
```

## 6. Clean up and report
```bash
if pgrep -af '[r]estate-server|[s]nc-restate|[r]esp_bench|[r]un.sh'; then
  echo "LEFT RUNNING, killing"; pkill -f '[r]estate-server|[s]nc-restate|[r]esp_bench|dc1-tb1/[r]un.sh'; sleep 5
fi
pgrep -af '[r]estate-server|[s]nc-restate|[r]esp_bench' || { rm -rf /srv/snc-data/dc1-tb1; ls /srv/snc-data; }
cd /home/claude/snc-server-os && git checkout -b r640-dc1-tb1 && git add bench/results/dc1-trackb/tb1-r640-restate-read \
  && git commit -m "dc1 TB-1: R640 Restate settlement probe read under the B2 workload" && git push -u origin r640-dc1-tb1
```
Report to cody:
- `exits.txt`;
- the full step-5 output;
- whether anything was left running;
- whether the push worked.

Do not interpret the numbers.
