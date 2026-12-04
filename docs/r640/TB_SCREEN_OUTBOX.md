# R640 card TB-S2: PostgreSQL outbox tuning screens OB-01..OB-12, with each configuration's blktrace sample

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS (every block starts with
`cd "$(git rev-parse --show-toplevel)"`, so the path and the user are whatever that checkout uses). Run exactly these
steps, in order, and nothing else. Run every block with the Bash timeout set to 600000 ms. Do not tune PostgreSQL, change
any flag, or run any other benchmark. If a step fails, stop and report the output.

**Before.** TB-ID passed 36 of 36 (`bench/results/dc1-trackb/TBID_RESULT.md`), which installed the pinned PostgreSQL
18.7 and libpq 19.0-2 packages. TB-S1 (Restate) is independent of this card; either can run first.

**Why.** The frozen tuning procedure (`CRITERIA.md`, tuning budget) screens each of the 12 qualified PostgreSQL
outbox configurations with one 30 s closed-loop run on the R640; the best one counts for B2. Each configuration's first R640
run also owes a 10 s `blktrace` sample that shows flush or FUA requests on the data device (`CRITERIA.md`, R640
identity check). This card does both for OB-01..OB-12, in order. Closed loop here means the frozen load shape (8
client threads, depth 1,024 each) offered far more than PostgreSQL can take (`--rate 1000000`), so every in-flight slot
stays busy. A screen measures throughput only, counted from the client's ack log as committed debits in the 30 s
after the 10 s warm-up (`bench/screen_rate.py`); the outbox workers apply the credits after that and are not timed: no probes, no SLO, and it does not drain. It is not a B2 result and
decides nothing about B2.

**Runs.** For each configuration: `identity.py --config` under its settings (fails closed), then the load (1M
accounts, then 10 s warm-up, 30 s window, 10 s drain bound, all transfers), with a root sampler taking the 10 s
`blktrace` sample 20 s after the load starts, while the accounts are being created. PostgreSQL runs as this user from
`/usr/lib/postgresql/18/bin`, with its data in the scratch directory, and its outbox workers (`PG_OUTBOX`) on the same 8 server cores. A load that exits
nonzero is recorded as `screen none` and the screens go on; that configuration cannot count and its blktrace gate is
not met. An identity mismatch, a missing server log or sample, or, after a clean load, no throughput or a sample with
no flush or FUA request stops the run with `INCOMPLETE`. The data disk is ext4, whose journal commits (process `jbd2`)
also flush, so the sample records flush and FUA requests by issuing process, and step 2 records an idle baseline.

**Time.** About 2 to 3 minutes per configuration, so 25 to 40 minutes in all: each run is 50 s plus PostgreSQL's
start, `initdb` and the creation of 1M accounts (not yet measured on the R640).
If the host must go down early, stop between configurations: kill the runner (`pkill -f '^/bin/bash bench/postgres/[s]creen_outbox'`),
which ends `INCOMPLETE` and copies what finished, then run steps 5 and 6 so the evidence is pushed before power-off.

**Writes.** A new scratch directory `/srv/snc-data/dc1-screen-ob` (about 1 to 3 GB per configuration, kept for review),
two logs next to it, and the results directory in the repo. `/srv/snc-data/dc1-tb1` and any
`/srv/snc-data/dc1-screen-ob` stay.
Do not touch the old VMFS HDD or any other device.

## 1. Update and check nothing is running and there is room
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main && git pull --ff-only \
  && git log --oneline -1 && grep -q "TB-S2" docs/r640/TB_SCREEN_OUTBOX.md && echo "card current"
git remote get-url origin; test -O .git && echo "checkout owned by $(id -un)"; command -v pkg-config || echo "NO pkg-config"
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data; du -sh /srv/snc-data/dc1-tb1
for p in /srv/snc-data/dc1-screen-ob /srv/snc-data/dc1-screen-ob.run.log /srv/snc-data/dc1-screen-ob.blk.log \
  /srv/snc-data/dc1-screen-ob.idle.txt bench/results/dc1-trackb/screen-r640-ob; do test -e "$p" && echo "EARLIER SCREEN EXISTS: $p"; done
pgrep -af '[s]nc_server|[n]et_bench|[r]esp_bench|[r]estate|[p]ostgres|[f]io( |$)|[b]lktrace|^/bin/bash bench/[b]lk_sample' || echo "nothing running"
```
The brackets in the patterns keep `pgrep -f` from matching the shell that runs it.
Stop and report if `git status` lists any change, the remote is not codypendant/SNC-server-OS, the checkout is not
owned by this user, `pkg-config` is missing, the pull fails, `card current` is missing, `/srv/snc-data` is not a mounted
device, less than 100 GB is free there, `EARLIER SCREEN EXISTS` is printed, or anything is running.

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
  | tee /srv/snc-data/dc1-screen-ob.idle.txt
```
This is the idle baseline: 10 s of the data disk with nothing of ours running. Stop and report if the install fails,
the model is not the Samsung `ARFX3840` data SSD, `NO SUDO` is printed (the sampler needs `sudo` without a prompt),
or no `queued` line is printed. Any counts are fine here; they are recorded next to the screens.

## 3. Build resp_bench with libpq (as TB-ID step 4)
```bash
cd "$(git rev-parse --show-toplevel)" && command -v pkg-config
dpkg-query -W -f='${Package} ${Version}\n' postgresql-18 postgresql-client-18 postgresql-18-jit libpq5 libpq-dev
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake -U '*LIBPQ*' build > /dev/null && cmake --build build -j 8 --target resp_bench
ldd build/resp_bench | grep libpq | tee /srv/snc-data/dc1-screen-ob.ldd.txt; /usr/lib/postgresql/18/bin/postgres --version
```
Stop and report if the five packages are not at the versions in `bench/results/dc1-trackb/pins.json`, the build
fails, or `ldd` shows no `libpq` line. The line is kept with the evidence.

## 4. Start the sampler (root) and the screens (this user), detached
`bench/blk_sample.sh` runs as root and only traces: for each configuration it waits for the runner's signal, records
10 s of `blktrace` on the data device, and writes the count of queued requests and of those with a flush or FUA flag.
It ends after OB-12 or when the runner exits. `bench/postgres/screen_outbox.sh` runs everything else as this user and
writes to the scratch directory; the results directory is filled only when it ends.
```bash
cd "$(git rev-parse --show-toplevel)"; S=/srv/snc-data/dc1-screen-ob; OUT=bench/results/dc1-trackb/screen-r640-ob
SRC=$(findmnt -no SOURCE /srv/snc-data); P=$(lsblk -no PKNAME "$SRC" | head -1); DEV=/dev/${P:-${SRC#/dev/}}
IDS="OB-01 OB-02 OB-03 OB-04 OB-05 OB-06 OB-07 OB-08 OB-09 OB-10 OB-11 OB-12"
if test -e "$S" || test -e "$OUT"; then echo "EARLIER RESULTS EXIST, stop"
elif ! sudo -n true; then echo "NO SUDO, stop"; else
  setsid nohup bench/postgres/screen_outbox.sh "$OUT" "$S" /usr/lib/postgresql/18/bin > "$S.run.log" 2>&1 < /dev/null &
  sleep 2; sudo -n setsid nohup bench/blk_sample.sh "$S" "$DEV" $IDS > "$S.blk.log" 2>&1 < /dev/null &
fi
sleep 30; cat "$S/report/status.txt" 2>/dev/null
pgrep -af '^/bin/bash bench/[b]lk_sample.sh' >/dev/null && echo "sampler running" || echo "SAMPLER NOT RUNNING"
pgrep -af '^/bin/bash bench/postgres/[s]creen_outbox.sh' >/dev/null && echo "runner running" || echo "RUNNER NOT RUNNING"
```
Stop and report if `status.txt` already shows `INCOMPLETE`, or either line says `NOT RUNNING`. If only the sampler is
missing, the runner stops itself at OB-01 with `no blktrace sample`.

Check progress every 10 minutes with this block until `status.txt` ends with a `runner exit` line:
```bash
S=/srv/snc-data/dc1-screen-ob; date -u; cat "$S/report/status.txt" 2>/dev/null; tail -c 300 "$S.run.log"
pgrep -af '[r]esp_bench' | cut -c1-80
```

## 5. Summary
```bash
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/screen-r640-ob; cat "$OUT/status.txt"
grep -q '^COMPLETE$' "$OUT/status.txt" && echo "TB-S2 COMPLETE" || echo "TB-S2 INCOMPLETE"
for f in "$OUT"/blk-OB-*.txt; do echo "$(basename "$f"): $(tr '\n' ' ' < "$f")"; done
for f in "$OUT"/rate-OB-*.txt; do echo "$(basename "$f"): $(cat "$f")"; done
grep -H -E '^load:|errors' "$OUT"/load-OB-*.txt
```

## 6. Make sure nothing runs, keep the evidence, and report
The scratch data in `/srv/snc-data/dc1-screen-ob` stays until cody has reviewed the results.
```bash
if pgrep -af '[p]ostgres|[r]esp_bench|[s]creen_outbox.sh|[b]lk_sample.sh|[b]lktrace'; then
  echo "LEFT RUNNING, killing"; pkill -f '[r]esp_bench|[s]creen_outbox.sh'; pkill -INT -f '[p]ostgres -D /srv/snc-data/dc1-screen-ob'
  sudo pkill -f '[b]lk_sample.sh|[b]lktrace'; sleep 5
fi
pgrep -af '[p]ostgres|[r]esp_bench|[b]lk_sample.sh|[b]lktrace' || echo "nothing running"
du -sh /srv/snc-data/dc1-screen-ob; df -BG --output=avail /srv/snc-data
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/screen-r640-ob
cp /srv/snc-data/dc1-screen-ob.run.log "$OUT/run.log"; cp /srv/snc-data/dc1-screen-ob.blk.log "$OUT/blk.log"
cp /srv/snc-data/dc1-screen-ob.idle.txt "$OUT/blk-idle.txt"; cp /srv/snc-data/dc1-screen-ob.ldd.txt "$OUT/ldd.txt"
git checkout -b r640-dc1-screen-ob && git add "$OUT" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
  commit -m "dc1 TB-S2: R640 PostgreSQL outbox tuning screens OB-01..OB-12 with blktrace samples" \
  && git push -u origin r640-dc1-screen-ob
git checkout main
```
Report to cody:
- `TB-S2 COMPLETE` or `TB-S2 INCOMPLETE`, and `status.txt`;
- the full step-5 output;
- whether anything was left running, the size of `/srv/snc-data/dc1-screen-ob` and the space left;
- whether the push worked.

Do not interpret the numbers or pick a configuration. Do not delete either scratch directory.
