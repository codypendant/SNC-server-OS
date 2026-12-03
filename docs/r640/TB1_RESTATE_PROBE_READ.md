# R640 card TB-1: which durable read Restate uses for the settlement probe

For Claude Code on the R640. Run exactly these steps, in order, and nothing else. Do not tune Restate, change any
flag, or run any other benchmark. If a step fails, stop and report the output.

**Why.** The Track B settlement probe (`docs/DIRECTION_COMPARISON_PLAN.md` 4.1) reads the target account once at
intended send + SLO. For B2 the SLO is 10 ms, and the reply must arrive within a further g = 1 ms. Two durable reads are
candidates, and this card only measures how fast each one answers under B2 load:
- a call to Restate's shared `get` handler through the ingress;
- a SQL point query of Restate's state table.

This is the only open item in `bench/results/dc1-trackb/FREEZE_PROPOSAL.md`. The numbers are not comparative results.

**Writes.** The only writes are a scratch directory `/srv/snc-data/dc1-tb1`, deleted in step 6, plus the results
directory in the repo. Do not touch the old VMFS HDD or any other device.

## 1. Update and check nothing is running
```bash
cd /home/claude/snc-server-os && git pull --ff-only && git log --oneline -1
pgrep -a 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|fio' || echo "nothing running"
for p in 18080 19070 15122 19080; do (echo > /dev/tcp/127.0.0.1/$p) 2>/dev/null && echo "port $p IN USE"; done; echo ports checked
```
Stop and report if anything is running or any port is in use.

## 2. Rust toolchain (user-local, only if missing)
Restate's service is built from `bench/restate` with Rust 1.97.0, the version pinned in `rust-toolchain.toml`. If
`~/.cargo/bin/cargo` does not exist, install rustup into the home directory. This uses no sudo and changes nothing
system-wide:
```bash
test -x ~/.cargo/bin/cargo || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
~/.cargo/bin/rustup --version
```

## 3. Build (Restate 1.8.1 is checked by sha256 in build.sh)
```bash
cd /home/claude/snc-server-os
bench/restate/build.sh && bench/restate/bin/restate-server --version
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build -j 8 --target resp_bench && ls -l build/resp_bench bench/restate/target/release/snc-restate
```

## 4. Two load points, each with the read probe (about 6 minutes)
Restate and its service run on the 8 PILOT-L server cores. resp_bench runs on the client cores, and the read probe runs on client core 18. The probe waits until every account exists, then 15 s of warm-up, then measures for 30 s inside the 60 s run.
Each point gets a fresh data directory.
```bash
cd /home/claude/snc-server-os; ulimit -n 65536
OUT=bench/results/dc1-trackb/tb1-r640-restate-read; mkdir -p "$OUT"
{ date -u; uname -r; git log --oneline -1; bench/restate/bin/restate-server --version; } > "$OUT/env.txt"
for R in 2000 5000; do
  export DLW_MNT=/srv/snc-data/dc1-tb1/r$R/mnt; mkdir -p "$DLW_MNT"
  taskset -c 2,4,6,8,10,12,14,16 python3 bench/durability/restate.py load bench/restate build/resp_bench \
    /srv/snc-data/dc1-tb1/r$R/acks --cpus 18,20,22,24,26,28,30,32 --threads 8 --conns 32 --depth 1024 \
    --objects 100000 --rate $R --warmup 10 --seconds 60 --transfer 100 --start-balance 1000000000000 \
    --probe-pct 1 --probe-slo-us 10000 > "$OUT/load-$R.txt" 2>&1 &
  L=$!
  taskset -c 18 python3 bench/restate/read_probe.py 15 30 100000 1024 > "$OUT/reads-$R.json"
  wait $L; echo "rate $R exit $?"
  cp /srv/snc-data/dc1-tb1/r$R/server.log "$OUT/server-$R.log"
done
```

## 5. Summary
```bash
cd /home/claude/snc-server-os; OUT=bench/results/dc1-trackb/tb1-r640-restate-read
for R in 2000 5000; do echo "== $R"; grep -E '^load:|ops/s|probe|transfer latency|drained|scheduled' "$OUT/load-$R.txt"; cat "$OUT/reads-$R.json"; done
```

## 6. Clean up and report
```bash
pgrep -a 'restate-server|snc-restate|resp_bench' || echo "nothing left running"
rm -rf /srv/snc-data/dc1-tb1 && ls /srv/snc-data
cd /home/claude/snc-server-os && git checkout -b r640-dc1-tb1 && git add bench/results/dc1-trackb/tb1-r640-restate-read \
  && git commit -m "dc1 TB-1: R640 Restate durable read latency under B2 load" && git push -u origin r640-dc1-tb1
```
Report to cody:
- the two `rate ... exit` lines;
- the full step-5 output;
- whether anything was left running;
- whether the push worked.

Do not interpret the numbers.
