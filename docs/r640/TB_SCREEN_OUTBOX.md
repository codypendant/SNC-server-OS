# R640 card TB-S2 rev 2: PostgreSQL outbox tuning screens OB-01..OB-12, with each configuration's blktrace sample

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

**Time.** About 40 minutes in all (TB-S1, the Restate twin of this card, took 37): about 3 minutes per configuration,
each run being 50 s plus PostgreSQL's start, `initdb` and the creation of 1M accounts.
If the host must go down early, stop between configurations: kill the runner (step 6a), which ends `INCOMPLETE` and
copies what finished, then run steps 5, 6a and 6b so the evidence is pushed before power-off.

**Root.** This user's `sudo` asks for a password, and Claude Code cannot answer a password prompt. The password must
never be typed into Claude Code, a file, a command line or a log. So the only root work, step 2, is one block that cody
pastes into his own SSH terminal on the R640, where `sudo` asks at its own prompt. No Claude Code block calls `sudo`.

**Checks.** Every leftover-process check matches exact process names (`pgrep -x`) or a command line anchored at its
start (`^/bin/bash bench/...`), so it cannot match the shell that runs it, whatever else that shell's command line holds.
Run each block exactly as written: no added pipes, `tail`, `sudo -S` or `sudo -v`.

**Writes.** A new scratch directory `/srv/snc-data/dc1-screen-ob` (about 1 to 3 GB per configuration, kept for review),
two logs next to it, and the results directory in the repo. `/srv/snc-data/dc1-tb1` and any
`/srv/snc-data/dc1-screen-ob` stay.
Do not touch the old VMFS HDD or any other device.

## 1. Update and check nothing is running and there is room (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main && git pull --ff-only \
  && git log --oneline -1 && grep -q "TB-S2 rev 2" docs/r640/TB_SCREEN_OUTBOX.md && echo "card current"
git remote get-url origin; test -O .git && echo "checkout owned by $(id -un)"; command -v pkg-config || echo "NO pkg-config"
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data; du -sh /srv/snc-data/dc1-tb1 /srv/snc-data/dc1-screen-rs
for p in /srv/snc-data/dc1-screen-ob /srv/snc-data/dc1-screen-ob.run.log /srv/snc-data/dc1-screen-ob.blk.log \
  /srv/snc-data/dc1-screen-ob.idle.txt /srv/snc-data/dc1-screen-ob.host.txt bench/results/dc1-trackb/screen-r640-ob; do test -e "$p" && echo "EARLIER SCREEN EXISTS: $p"; done
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|fio|blktrace'
  pgrep -af '^/bin/bash bench/'; } || echo "nothing running"
grep -h ' upgrade ' /var/log/dpkg.log | tail -n 20
```
The last line lists the latest package upgrades (for the record only).
Stop and report if `git status` lists any change, the remote is not codypendant/SNC-server-OS, the checkout is not
owned by this user, `pkg-config` is missing, the pull fails, `card current` is missing, `/srv/snc-data` is not a mounted
device, less than 100 GB is free there, `EARLIER SCREEN EXISTS` is printed, or anything is running.

## 2. Root: host settings, blktrace, idle baseline, sampler (cody, in his own SSH terminal)
`bench/root_prep.sh` does all the root work and stops at the first failure: sets the governor and
`numa_balancing` (they reset at every reboot, `docs/r640/README.md`), installs `blktrace` if missing (without
recommended packages), checks the data device is the Samsung `ARFX3840` SSD, records a 10 s idle baseline of it with
nothing of ours running, and starts `bench/blk_sample.sh` detached. The sampler only traces: for each configuration it
waits for the runner's signal, records 10 s of `blktrace`, and writes the count of queued requests and of those with a
flush or FUA flag. It ends after OB-12 or when the runner exits. cody pastes this line into his SSH terminal and types
the password only at `sudo`'s own prompt:
```bash
cd /home/solo/SNC-server-OS && sudo bench/root_prep.sh /srv/snc-data/dc1-screen-ob OB-01 OB-02 OB-03 OB-04 OB-05 OB-06 OB-07 OB-08 OB-09 OB-10 OB-11 OB-12
```
It must end with `ROOT STEP OK`, with the governor line `72 performance` and `numa_balancing 0` above it (kept in
`host.txt`); any idle counts are fine.
Then cody tells Claude Code to go on with step 3.

## 3. Build resp_bench with libpq (Claude Code, as TB-ID step 4)
```bash
cd "$(git rev-parse --show-toplevel)" && command -v pkg-config
dpkg-query -W -f='${Package} ${Version}\n' postgresql-18 postgresql-client-18 postgresql-18-jit libpq5 libpq-dev
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake -U '*LIBPQ*' build > /dev/null && cmake --build build -j 8 --target resp_bench && echo "BUILD OK"
ldd build/resp_bench | grep libpq > /srv/snc-data/dc1-screen-ob.ldd.txt; cat /srv/snc-data/dc1-screen-ob.ldd.txt
/usr/lib/postgresql/18/bin/postgres --version; cat /srv/snc-data/dc1-screen-ob.idle.txt
pgrep -af '^/bin/bash bench/blk_sample.sh' > /dev/null && echo "sampler waiting" || echo "SAMPLER NOT RUNNING"
```
Stop and report if the five packages are not at the versions in `bench/results/dc1-trackb/pins.json`, `BUILD OK` is
missing, `ldd` shows no `libpq` line, the idle file has no `queued` line, or `SAMPLER NOT RUNNING` is printed.

## 4. Start the screens (Claude Code, this user), detached
`bench/postgres/screen_outbox.sh` runs everything but the sampler as this user and writes to the scratch directory;
the results directory is filled only when it ends.
```bash
cd "$(git rev-parse --show-toplevel)"; S=/srv/snc-data/dc1-screen-ob; OUT=bench/results/dc1-trackb/screen-r640-ob
if test -e "$S" || test -e "$OUT"; then echo "EARLIER RESULTS EXIST, stop"; else
  setsid nohup bench/postgres/screen_outbox.sh "$OUT" "$S" /usr/lib/postgresql/18/bin > "$S.run.log" 2>&1 < /dev/null &
fi
sleep 30; cat "$S/report/status.txt" 2>/dev/null
pgrep -af '^/bin/bash bench/blk_sample.sh' > /dev/null && echo "sampler running" || echo "SAMPLER NOT RUNNING"
pgrep -af '^/bin/bash bench/postgres/screen_outbox.sh' > /dev/null && echo "runner running" || echo "RUNNER NOT RUNNING"
```
Stop and report if `status.txt` already shows `INCOMPLETE`, or either line says `NOT RUNNING`. If only the sampler is
missing, the runner stops itself at OB-01 with `no blktrace sample`.

Check progress every 10 minutes with this block until `status.txt` ends with a `runner exit` line:
```bash
S=/srv/snc-data/dc1-screen-ob; date -u; cat "$S/report/status.txt" 2>/dev/null; tail -c 300 "$S.run.log"
pgrep -a -x resp_bench | cut -c1-80
```

## 5. Summary (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/screen-r640-ob; cat "$OUT/status.txt"
grep -q '^COMPLETE$' "$OUT/status.txt" && echo "TB-S2 COMPLETE" || echo "TB-S2 INCOMPLETE"
for f in "$OUT"/blk-OB-*.txt; do echo "$(basename "$f"): $(tr '\n' ' ' < "$f")"; done
for f in "$OUT"/rate-OB-*.txt; do echo "$(basename "$f"): $(cat "$f")"; done
grep -H -E '^load:|errors' "$OUT"/load-OB-*.txt
```

## 6a. Make sure nothing of this user's runs (Claude Code, a block of its own)
```bash
pkill -f '^/bin/bash bench/postgres/screen_outbox.sh'; pkill -x resp_bench
pkill -INT -f '^/usr/lib/postgresql/18/bin/postgres -D /srv/snc-data/dc1-screen-ob'; sleep 5
{ pgrep -a -x 'resp_bench|postgres|blktrace'; pgrep -af '^/bin/bash bench/'; } || echo "nothing running"
```
At the normal end every kill finds nothing. If `blk_sample.sh` or `blktrace` is still listed, they are root's: cody
stops them in his SSH terminal with `sudo pkill -f '^/bin/bash bench/blk_sample.sh'; sudo pkill -x blktrace`.

## 6b. Keep the evidence and push (Claude Code)
The scratch data in `/srv/snc-data/dc1-screen-ob` stays until cody has reviewed the results.
```bash
du -sh /srv/snc-data/dc1-screen-ob; df -BG --output=avail /srv/snc-data
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/screen-r640-ob
cp /srv/snc-data/dc1-screen-ob.run.log "$OUT/run.log"; cp /srv/snc-data/dc1-screen-ob.blk.log "$OUT/blk.log"
cp /srv/snc-data/dc1-screen-ob.idle.txt "$OUT/blk-idle.txt"; cp /srv/snc-data/dc1-screen-ob.ldd.txt "$OUT/ldd.txt"
cp /srv/snc-data/dc1-screen-ob.host.txt "$OUT/host.txt"
git checkout -b r640-dc1-screen-ob && git add "$OUT" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
  commit -m "dc1 TB-S2: R640 PostgreSQL outbox tuning screens OB-01..OB-12" \
  && git push -u origin r640-dc1-screen-ob
git checkout main
```
Report to cody:
- `TB-S2 COMPLETE` or `TB-S2 INCOMPLETE`, and `status.txt`;
- the full step-5 output;
- whether anything was left running, the size of `/srv/snc-data/dc1-screen-ob` and the space left;
- whether the push worked.

Do not interpret the numbers or pick a configuration. Do not delete either scratch directory.
