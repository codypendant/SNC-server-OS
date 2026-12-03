# R640 card TB-1: which durable read Restate uses for the settlement probe

For Claude Code on the R640. Run exactly these steps, in order, and nothing else. Run every block with the Bash
timeout set to 600000 ms; steps 3 and 4 take several minutes. Do not tune Restate, change any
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
cd /home/claude/snc-server-os && git status --short && git fetch origin && git checkout main && git pull --ff-only \
  && git log --oneline -1 && test -f bench/restate/read_probe.py && echo "card code present"
findmnt /srv/snc-data
pgrep -af '[s]nc_server|[n]et_bench|[r]esp_bench|[r]estate|[r]ead_probe|[p]ostgres|[f]io( |$)' || echo "nothing running"
for p in 18080 19070 15122 19080; do (echo > /dev/tcp/127.0.0.1/$p) 2>/dev/null && echo "port $p IN USE"; done; echo ports checked
```
The brackets in the patterns keep `pgrep -f` from matching the shell that runs it.
Stop and report if `git status` lists any change, the checkout or pull fails, `card code present` is missing,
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

## 4. Two load points, each with the read probe (about 5 minutes each)
Restate and its service run on the 8 PILOT-L server cores, and resp_bench on the client cores. The read probe runs on
core 34, which nothing else uses. It waits until every account exists, then 15 s of warm-up, then measures for 30 s
inside the 60 s run. Each point gets a fresh data directory. Run 4a, then 4b; they differ only in the first line.

### 4a
```bash
R=2000; cd /home/claude/snc-server-os; OUT=bench/results/dc1-trackb/tb1-r640-restate-read; mkdir -p "$OUT"
{ date -u; uname -r; git log --oneline -1; bench/restate/bin/restate-server --version; } > "$OUT/env.txt"
export DLW_MNT=/srv/snc-data/dc1-tb1/r$R/mnt; mkdir -p "$DLW_MNT"
taskset -c 2,4,6,8,10,12,14,16 python3 bench/durability/restate.py load bench/restate build/resp_bench \
  /srv/snc-data/dc1-tb1/r$R/acks --cpus 18,20,22,24,26,28,30,32 --threads 8 --conns 32 --depth 1024 \
  --objects 100000 --rate $R --warmup 10 --seconds 60 --transfer 100 --start-balance 1000000000000 \
  --probe-pct 1 --probe-slo-us 10000 > "$OUT/load-$R.txt" 2>&1 &
L=$!
taskset -c 34 python3 bench/restate/read_probe.py 15 30 100000 1024 > "$OUT/reads-$R.json"; echo "probe exit $?"
wait $L; echo "rate $R exit $?"
cp /srv/snc-data/dc1-tb1/r$R/server.log "$OUT/server-$R.log"
```

### 4b
The same block as 4a with the first line changed to `R=5000; ...` and the `env.txt` line left out:
```bash
R=5000; cd /home/claude/snc-server-os; OUT=bench/results/dc1-trackb/tb1-r640-restate-read
export DLW_MNT=/srv/snc-data/dc1-tb1/r$R/mnt; mkdir -p "$DLW_MNT"
taskset -c 2,4,6,8,10,12,14,16 python3 bench/durability/restate.py load bench/restate build/resp_bench \
  /srv/snc-data/dc1-tb1/r$R/acks --cpus 18,20,22,24,26,28,30,32 --threads 8 --conns 32 --depth 1024 \
  --objects 100000 --rate $R --warmup 10 --seconds 60 --transfer 100 --start-balance 1000000000000 \
  --probe-pct 1 --probe-slo-us 10000 > "$OUT/load-$R.txt" 2>&1 &
L=$!
taskset -c 34 python3 bench/restate/read_probe.py 15 30 100000 1024 > "$OUT/reads-$R.json"; echo "probe exit $?"
wait $L; echo "rate $R exit $?"
cp /srv/snc-data/dc1-tb1/r$R/server.log "$OUT/server-$R.log"
```

## 5. Summary
```bash
cd /home/claude/snc-server-os; OUT=bench/results/dc1-trackb/tb1-r640-restate-read
for R in 2000 5000; do echo "== $R"; grep -E '^load:|ops/s|probe|transfer latency|drained|scheduled' "$OUT/load-$R.txt"; cat "$OUT/reads-$R.json"; done
```

## 6. Clean up and report
```bash
if pgrep -af '[r]estate-server|[s]nc-restate|[r]esp_bench|[r]ead_probe'; then
  echo "LEFT RUNNING, killing"; pkill -f '[r]estate-server|[s]nc-restate|[r]esp_bench|[r]ead_probe'; sleep 5
fi
pgrep -af '[r]estate-server|[s]nc-restate|[r]esp_bench|[r]ead_probe' || { rm -rf /srv/snc-data/dc1-tb1; ls /srv/snc-data; }
cd /home/claude/snc-server-os && git checkout -b r640-dc1-tb1 && git add bench/results/dc1-trackb/tb1-r640-restate-read \
  && git commit -m "dc1 TB-1: R640 Restate durable read latency under B2 load" && git push -u origin r640-dc1-tb1
```
Report to cody:
- the `probe exit` and `rate ... exit` lines from 4a and 4b;
- the full step-5 output;
- whether anything was left running;
- whether the push worked.

Do not interpret the numbers.
