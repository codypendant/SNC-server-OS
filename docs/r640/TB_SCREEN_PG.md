# R640 card TB-S3: PostgreSQL B1 tuning screens PG-01..PG-12, with each configuration's blktrace sample

**Time: about 40 minutes** (TB-S2, the outbox twin of this card, took about as long): about 3 minutes per
configuration.

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS (every block starts with
`cd "$(git rev-parse --show-toplevel)"`). Run exactly these steps, in order, and nothing else. Run every block with the
Bash timeout set to 600000 ms. Do not tune PostgreSQL, change any flag, or run any other benchmark. If a step says
stop, stop and report the output.

**Authorization.** cody resumed B1 on 2026-12-10 (`docs/handoff/TRACK_B_B1_Resume_Owner_Decision.md`). This card runs
only when cody hands it over.

**Why.** The frozen tuning procedure (`bench/results/dc1-trackb/CRITERIA.md`, tuning budget) screens each of the 12
qualified PostgreSQL B1 configurations with one 30 s closed-loop run on the R640, and the best one counts for B1. Each
configuration's first R640 run also owes a 10 s `blktrace` sample showing flush or FUA requests on the data device
(R640 identity check). This card does both for PG-01..PG-12, in order. It is TB-S2's procedure with B1's PostgreSQL
(`bench/postgres/schema.sql`, no outbox) at B1's 20% transfer point (`--transfer 20 --reads 50`: 40% reads, 40%
deposits, 20% transfers), so reads, deposits and transfers all weigh in the choice. A screen measures throughput
only: the acknowledged deposits and transfers in the 30 s after the 10 s warm-up, from the client's ack log
(`bench/screen_rate.py`; reads are not in the ack log, so the number is about 60% of all operations). There are no
probes, no SLO and no drain requirement. It is not a B1 result and decides nothing about B1.

**Runs.** For each configuration: `identity.py --config` under its settings (fails closed), then the load (1M
accounts, then 10 s warm-up, 30 s window, 10 s drain bound), with the root sampler taking the 10 s `blktrace` sample
20 s after the load starts. PostgreSQL runs as this user from `/usr/lib/postgresql/18/bin`, with its data in the scratch
directory, on the 8 server cores. A load that exits nonzero is recorded as `screen none` and the screens go on; that
configuration cannot count and its blktrace gate is not met. An identity mismatch, a missing server log or sample, or,
after a clean load, no throughput or a sample with no flush or FUA request stops the run with `INCOMPLETE`.

**Root.** Under cody's decision of 2026-12-06 (`docs/r640/README.md`, Root), step 2 is run by Claude Code itself
with `sudo -n`, and its evidence records `sudo -n -l` and `ls -l bench/root_prep.sh`.

**Writes.** A new scratch directory `/srv/snc-data/dc1-screen-pg` (about 1 to 3 GB per configuration, kept), files
next to it, and the results directory in the repo, pushed to branch `r640-dc1-screen-pg`. Nothing else under
`/srv/snc-data` is touched. Do not touch the old VMFS HDD or any other device.

**Safe to stop** between configurations: run step 6a (the runner ends `INCOMPLETE` and copies what finished), then
steps 5, 6a and 6b so the evidence is pushed before power-off.

## 1. Update and check nothing is running and there is room (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main && git pull --ff-only \
  && git log --oneline -1 && grep -q "TB-S3: PostgreSQL B1" docs/r640/TB_SCREEN_PG.md && echo "card current"
git remote get-url origin; test -O .git && echo "checkout owned by $(id -un)"; command -v pkg-config || echo "NO pkg-config"
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data
for p in /srv/snc-data/dc1-screen-pg /srv/snc-data/dc1-screen-pg.run.log /srv/snc-data/dc1-screen-pg.blk.log \
  /srv/snc-data/dc1-screen-pg.idle.txt /srv/snc-data/dc1-screen-pg.host.txt bench/results/dc1-trackb/screen-r640-pg; do test -e "$p" && echo "EARLIER SCREEN EXISTS: $p"; done
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|fio|blktrace'
  pgrep -af '^/bin/bash bench/'; pgrep -af '^python3 bench/'; } || echo "nothing running"
grep -h ' upgrade ' /var/log/dpkg.log | tail -n 20
```
The last line lists the latest package upgrades (for the record only).
Stop and report if `git status` lists any change, the remote is not codypendant/SNC-server-OS, the checkout is not
owned by this user, `pkg-config` is missing, the pull fails, `card current` is missing, `/srv/snc-data` is not a mounted
device, less than 100 GB is free there, `EARLIER SCREEN EXISTS` is printed, or anything is running.

## 2. Root: host settings, blktrace, idle baseline, sampler (Claude Code, `sudo -n`)
`bench/root_prep.sh` sets the governor and `numa_balancing` (they reset at every reboot), installs `blktrace` if
missing, checks the data device is the Samsung `ARFX3840` SSD, records a 10 s idle baseline, and starts
`bench/blk_sample.sh` detached, which takes one 10 s sample per configuration when the runner signals it.
```bash
cd "$(git rev-parse --show-toplevel)"; { sudo -n -l; ls -l bench/root_prep.sh; } > /srv/snc-data/dc1-screen-pg.sudo.txt 2>&1; cat /srv/snc-data/dc1-screen-pg.sudo.txt
sudo -n bench/root_prep.sh /srv/snc-data/dc1-screen-pg PG-01 PG-02 PG-03 PG-04 PG-05 PG-06 PG-07 PG-08 PG-09 PG-10 PG-11 PG-12
```
It must end with `ROOT STEP OK`, with the governor line `72 performance` and `numa_balancing 0` above it; any idle
counts are fine. Stop and report otherwise.

## 3. Build resp_bench with libpq (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && command -v pkg-config
dpkg-query -W -f='${Package} ${Version}\n' postgresql-18 postgresql-client-18 postgresql-18-jit libpq5 libpq-dev
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake -U '*LIBPQ*' build > /dev/null && cmake --build build -j 8 --target resp_bench && echo "BUILD OK"
ldd build/resp_bench | grep libpq > /srv/snc-data/dc1-screen-pg.ldd.txt; cat /srv/snc-data/dc1-screen-pg.ldd.txt
/usr/lib/postgresql/18/bin/postgres --version; cat /srv/snc-data/dc1-screen-pg.idle.txt
pgrep -af '^/bin/bash bench/blk_sample.sh' > /dev/null && echo "sampler waiting" || echo "SAMPLER NOT RUNNING"
```
Stop and report if the five packages are not at the versions in `bench/results/dc1-trackb/pins.json`, `BUILD OK` is
missing, `ldd` shows no `libpq` line, the idle file has no `queued` line, or `SAMPLER NOT RUNNING` is printed.

## 4. Start the screens (Claude Code), detached
`bench/postgres/screen_b1.sh` runs everything but the sampler as this user and writes to the scratch directory; the
results directory is filled only when it ends.
```bash
cd "$(git rev-parse --show-toplevel)"; S=/srv/snc-data/dc1-screen-pg; OUT=bench/results/dc1-trackb/screen-r640-pg
if test -e "$S" || test -e "$OUT"; then echo "EARLIER RESULTS EXIST, stop"; else
  setsid nohup bench/postgres/screen_b1.sh "$OUT" "$S" /usr/lib/postgresql/18/bin > "$S.run.log" 2>&1 < /dev/null &
fi
sleep 30; cat "$S/report/status.txt" 2>/dev/null
pgrep -af '^/bin/bash bench/blk_sample.sh' > /dev/null && echo "sampler running" || echo "SAMPLER NOT RUNNING"
pgrep -af '^/bin/bash bench/postgres/screen_b1.sh' > /dev/null && echo "runner running" || echo "RUNNER NOT RUNNING"
```
Stop and report if `status.txt` already shows `INCOMPLETE`, or either line says `NOT RUNNING`.

Then repeat this block every few minutes until `status.txt` ends with a `runner exit` line. If the harness blocks a
long `sleep`, poll from a monitor instead; the runner is detached and times itself:
```bash
S=/srv/snc-data/dc1-screen-pg; date -u; cat "$S/report/status.txt" 2>/dev/null; tail -c 300 "$S.run.log"
pgrep -a -x resp_bench | cut -c1-80
```

## 5. Summary (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/screen-r640-pg; cat "$OUT/status.txt"
grep -q '^COMPLETE$' "$OUT/status.txt" && echo "TB-S3 COMPLETE" || echo "TB-S3 INCOMPLETE"
for f in "$OUT"/blk-PG-*.txt; do echo "$(basename "$f"): $(tr '\n' ' ' < "$f")"; done
for f in "$OUT"/rate-PG-*.txt; do echo "$(basename "$f"): $(cat "$f")"; done
grep -H -E '^load:|errors' "$OUT"/load-PG-*.txt
```

## 6a. Make sure nothing runs (Claude Code, a block of its own)
```bash
pkill -f '^/bin/bash bench/postgres/screen_b1.sh'; pkill -x resp_bench
pkill -INT -f '^/usr/lib/postgresql/18/bin/postgres -D /srv/snc-data/dc1-screen-pg'; sleep 5
sudo -n pkill -f '^/bin/bash bench/blk_sample.sh'; sudo -n pkill -x blktrace; sleep 2
{ pgrep -a -x 'resp_bench|postgres|blktrace'; pgrep -af '^/bin/bash bench/'; } || echo "nothing running"
```
At the normal end every kill finds nothing.

## 6b. Keep the evidence and push (Claude Code)
The scratch data in `/srv/snc-data/dc1-screen-pg` stays.
```bash
du -sh /srv/snc-data/dc1-screen-pg; df -BG --output=avail /srv/snc-data
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/screen-r640-pg; P=/srv/snc-data/dc1-screen-pg
cp $P.run.log "$OUT/run.log"; cp $P.blk.log "$OUT/blk.log"; cp $P.idle.txt "$OUT/blk-idle.txt"; cp $P.ldd.txt "$OUT/ldd.txt"
cp $P.host.txt "$OUT/host.txt"; cp $P.sudo.txt "$OUT/sudo.txt"
git checkout -b r640-dc1-screen-pg && git add "$OUT" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
  commit -m "dc1 TB-S3: R640 PostgreSQL B1 tuning screens PG-01..PG-12" \
  && git push -u origin r640-dc1-screen-pg && git ls-remote origin r640-dc1-screen-pg
git checkout main
```
Report to cody:
- `TB-S3 COMPLETE` or `TB-S3 INCOMPLETE`, and `status.txt`;
- the full step-5 output;
- whether anything was left running, the size of `/srv/snc-data/dc1-screen-pg` and the space left;
- whether the push worked (the `ls-remote` line).

Do not interpret the numbers or pick a configuration. Do not delete the scratch directory.
