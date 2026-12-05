# R640 card TB-S1: Restate tuning screens RS-01..RS-12, with each configuration's blktrace sample

**Ran 2026-12-04 (`bench/results/dc1-trackb/TBS1_RESULT.md`). Do not run it again as written:** its step-6
`pgrep -f '[b]lktrace'` matched its own shell through the commit message and killed it, and its `sudo -n` blocks need a
password this user's `sudo` asks for. `TB_SCREEN_OUTBOX.md` rev 2 shows the fixed pattern (`docs/r640/README.md`).

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS (every block starts with
`cd "$(git rev-parse --show-toplevel)"`, so the path and the user are whatever that checkout uses). Run exactly these
steps, in order, and nothing else. Run every block with the Bash timeout set to 600000 ms. Do not tune Restate, change
any flag, or run any other benchmark. If a step fails, stop and report the output.

**Before.** TB-ID passed 36 of 36 (`bench/results/dc1-trackb/TBID_RESULT.md`) and TB-1 is recorded
(`TB1_RESULT.md`, Codex's assessment in `docs/handoff/TRACK_B_TB1_Codex_Assessment.md`).

**Why.** The frozen tuning procedure (`CRITERIA.md`, tuning budget) screens each of the 12 qualified Restate
configurations with one 30 s closed-loop run on the R640; the best one counts for B2. Each configuration's first R640
run also owes a 10 s `blktrace` sample that shows flush or FUA requests on the data device (`CRITERIA.md`, R640
identity check). This card does both for RS-01..RS-12, in order. Closed loop here means the frozen load shape (8
client threads, depth 1,024 each) offered far more than Restate can take (`--rate 1000000`), so every in-flight slot
stays busy. A screen measures throughput only, counted from the client's ack log as replies in the 30 s after
the 10 s warm-up (`bench/screen_rate.py`): no probes, no SLO, and it does not drain. It is not a B2 result and
decides nothing about B2.

**Runs.** For each configuration: `identity.py --config` under its settings (fails closed), then the load (1M
accounts, then 10 s warm-up, 30 s window, 10 s drain bound, all transfers), with a root sampler taking the 10 s
`blktrace` sample 20 s after the load starts, while the accounts are being created through Restate. A load that exits
nonzero is recorded as `screen none` and the screens go on; that configuration cannot count and its blktrace gate is
not met. An identity mismatch, a missing server log or sample, or, after a clean load, no throughput or a sample with
no flush or FUA request stops the run with `INCOMPLETE`. The data disk is ext4, whose journal commits (process `jbd2`)
also flush, so the sample records flush and FUA requests by issuing process, and step 2 records an idle baseline.

**Time.** About 3 to 5 minutes per configuration, so 40 to 60 minutes in all. Creating the 1M accounts took 120 s at
64 connections per thread in TB-1.
If the host must go down early, stop between configurations: kill the runner (`pkill -f '^/bin/bash bench/restate/[s]creen_run'`),
which ends `INCOMPLETE` and copies what finished, then run steps 5 and 6 so the evidence is pushed before power-off.

**Writes.** A new scratch directory `/srv/snc-data/dc1-screen-rs` (about 2 to 4 GB per configuration, kept for review),
two logs next to it, and the results directory in the repo. `/srv/snc-data/dc1-tb1` stays: Codex asked to keep it.
Do not touch the old VMFS HDD or any other device.

## 1. Update and check nothing is running and there is room
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main && git pull --ff-only \
  && git log --oneline -1 && grep -q "TB-S1" docs/r640/TB_SCREEN_RESTATE.md && echo "card current"
git remote get-url origin; test -O .git && echo "checkout owned by $(id -un)"; command -v pkg-config || echo "NO pkg-config"
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data; du -sh /srv/snc-data/dc1-tb1
for p in /srv/snc-data/dc1-screen-rs /srv/snc-data/dc1-screen-rs.run.log /srv/snc-data/dc1-screen-rs.blk.log \
  /srv/snc-data/dc1-screen-rs.idle.txt bench/results/dc1-trackb/screen-r640-rs; do test -e "$p" && echo "EARLIER SCREEN EXISTS: $p"; done
pgrep -af '[s]nc_server|[n]et_bench|[r]esp_bench|[r]estate|[p]ostgres|[f]io( |$)|[b]lktrace|^/bin/bash bench/[b]lk_sample' || echo "nothing running"
for p in 18080 19070 15122 19080; do (echo > /dev/tcp/127.0.0.1/$p) 2>/dev/null && echo "port $p IN USE"; done; echo ports checked
```
The brackets in the patterns keep `pgrep -f` from matching the shell that runs it.
Stop and report if `git status` lists any change, the remote is not codypendant/SNC-server-OS, the checkout is not
owned by this user, `pkg-config` is missing, the pull fails, `card current` is missing, `/srv/snc-data` is not a mounted
device, less than 100 GB is free there, `EARLIER SCREEN EXISTS` is printed, anything is running, or any port is in use.

## 1b. Host settings (they reset at every reboot; `docs/r640/README.md`)
```bash
echo performance | sudo tee /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor > /dev/null
sudo sysctl -w kernel.numa_balancing=0
cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor | sort | uniq -c
cat /proc/sys/kernel/numa_balancing
```
Stop and report unless the output is `72 performance` and `0`.

## 2. blktrace and the data device
```bash
cd "$(git rev-parse --show-toplevel)" && export DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=l \
  && sudo -E apt-get install -y -q -o Dpkg::Options::=--force-confold blktrace && blktrace -V
SRC=$(findmnt -no SOURCE /srv/snc-data); P=$(lsblk -no PKNAME "$SRC" | head -1); DEV=/dev/${P:-${SRC#/dev/}}
echo "data device $DEV"; lsblk -dno NAME,MODEL,SIZE,ROTA "$DEV"
mountpoint -q /sys/kernel/debug || sudo mount -t debugfs none /sys/kernel/debug
sudo -n true && echo "sudo ok" || echo "NO SUDO"
sudo -n blktrace -d "$DEV" -w 10 -o - | blkparse -q -i - -f '%a %d %C\n' \
  | awk '$1 == "Q" { n++; if ($2 ~ /F/) { f++; by[$3]++ } } END { printf "queued %d\nflush_or_fua %d\n", n, f; for (c in by) printf "by %s %d\n", c, by[c] }' \
  | tee /srv/snc-data/dc1-screen-rs.idle.txt
```
This is the idle baseline: 10 s of the data disk with nothing of ours running. Stop and report if the install fails,
the model is not the Samsung `ARFX3840` data SSD, `NO SUDO` is printed (the sampler needs `sudo` without a prompt),
or no `queued` line is printed. Any counts are fine here; they are recorded next to the screens.

## 3. Build (as TB-1; Restate 1.8.1 is checked by sha256 in build.sh)
```bash
cd "$(git rev-parse --show-toplevel)"
bench/restate/build.sh && bench/restate/bin/restate-server --version
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build -j 8 --target resp_bench && ls -l build/resp_bench bench/restate/target/release/snc-restate
```

## 4. Start the sampler (root) and the screens (this user), detached
`bench/blk_sample.sh` runs as root and only traces: for each configuration it waits for the runner's signal, records
10 s of `blktrace` on the data device, and writes the count of queued requests and of those with a flush or FUA flag.
It ends after RS-12 or when the runner exits. `bench/restate/screen_run.sh` runs everything else as this user and
writes to the scratch directory; the results directory is filled only when it ends.
```bash
cd "$(git rev-parse --show-toplevel)"; S=/srv/snc-data/dc1-screen-rs; OUT=bench/results/dc1-trackb/screen-r640-rs
SRC=$(findmnt -no SOURCE /srv/snc-data); P=$(lsblk -no PKNAME "$SRC" | head -1); DEV=/dev/${P:-${SRC#/dev/}}
IDS="RS-01 RS-02 RS-03 RS-04 RS-05 RS-06 RS-07 RS-08 RS-09 RS-10 RS-11 RS-12"
if test -e "$S" || test -e "$OUT"; then echo "EARLIER RESULTS EXIST, stop"
elif ! sudo -n true; then echo "NO SUDO, stop"; else
  setsid nohup bench/restate/screen_run.sh "$OUT" "$S" > "$S.run.log" 2>&1 < /dev/null &
  sleep 2; sudo -n setsid nohup bench/blk_sample.sh "$S" "$DEV" $IDS > "$S.blk.log" 2>&1 < /dev/null &
fi
sleep 30; cat "$S/report/status.txt" 2>/dev/null
pgrep -af '^/bin/bash bench/[b]lk_sample.sh' >/dev/null && echo "sampler running" || echo "SAMPLER NOT RUNNING"
pgrep -af '^/bin/bash bench/restate/[s]creen_run.sh' >/dev/null && echo "runner running" || echo "RUNNER NOT RUNNING"
```
Stop and report if `status.txt` already shows `INCOMPLETE`, or either line says `NOT RUNNING`. If only the sampler is
missing, the runner stops itself at RS-01 with `no blktrace sample`.

Check progress every 10 minutes with this block until `status.txt` ends with a `runner exit` line:
```bash
S=/srv/snc-data/dc1-screen-rs; date -u; cat "$S/report/status.txt" 2>/dev/null; tail -c 300 "$S.run.log"
pgrep -af '[r]esp_bench' | cut -c1-80
```

## 5. Summary
```bash
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/screen-r640-rs; cat "$OUT/status.txt"
grep -q '^COMPLETE$' "$OUT/status.txt" && echo "TB-S1 COMPLETE" || echo "TB-S1 INCOMPLETE"
for f in "$OUT"/blk-RS-*.txt; do echo "$(basename "$f"): $(tr '\n' ' ' < "$f")"; done
for f in "$OUT"/rate-RS-*.txt; do echo "$(basename "$f"): $(cat "$f")"; done
grep -H -E '^load:|errors' "$OUT"/load-RS-*.txt
```

## 6. Make sure nothing runs, keep the evidence, and report
The scratch data in `/srv/snc-data/dc1-screen-rs` stays until cody has reviewed the results.
```bash
if pgrep -af '[r]estate-server|[s]nc-restate|[r]esp_bench|[s]creen_run.sh|[b]lk_sample.sh|[b]lktrace'; then
  echo "LEFT RUNNING, killing"; pkill -f '[r]estate-server|[s]nc-restate|[r]esp_bench|[s]creen_run.sh'
  sudo pkill -f '[b]lk_sample.sh|[b]lktrace'; sleep 5
fi
pgrep -af '[r]estate-server|[s]nc-restate|[r]esp_bench|[b]lk_sample.sh|[b]lktrace' || echo "nothing running"
du -sh /srv/snc-data/dc1-screen-rs; df -BG --output=avail /srv/snc-data
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/screen-r640-rs
cp /srv/snc-data/dc1-screen-rs.run.log "$OUT/run.log"; cp /srv/snc-data/dc1-screen-rs.blk.log "$OUT/blk.log"
cp /srv/snc-data/dc1-screen-rs.idle.txt "$OUT/blk-idle.txt"
git checkout -b r640-dc1-screen-rs && git add "$OUT" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
  commit -m "dc1 TB-S1: R640 Restate tuning screens RS-01..RS-12 with blktrace samples" \
  && git push -u origin r640-dc1-screen-rs
git checkout main
```
Report to cody:
- `TB-S1 COMPLETE` or `TB-S1 INCOMPLETE`, and `status.txt`;
- the full step-5 output;
- whether anything was left running, the size of `/srv/snc-data/dc1-screen-rs` and the space left;
- whether the push worked.

Do not interpret the numbers or pick a configuration. Do not delete either scratch directory.
