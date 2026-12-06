# R640 card TB-B2: B2 capacity at SLO on full settlement, and recovery, one session of one system

TB-B2 rev 5.

**Duration: about 55 minutes per session; one to three sessions per system.**

**Authorized by cody on 2026-12-05 at 22:10 UTC** (`docs/handoff/TRACK_B_B2_Codex_Amendment_Verification.md`), as written, starting with restate. Rev 5 changes only how the session is named and found (step 2 lines, `s2*` in steps 3, 4 and 6b), after a pasted date format was lost on 2026-12-05; the procedure is unchanged. Codex approved the runner (PR #233). It
runs the frozen criteria with cody's amendment 1 (`bench/results/dc1-trackb/CRITERIA.md`, "Amendments after the
freeze"; `docs/handoff/TRACK_B_B2_Owner_Amendments.md`): at least 527 probes per bisection step and 2,836 per
confirmation run (A1); the recovery kill aimed at 130 s and accepted 120 to 140 s (A2); no recovery run without a
measured capacity (I1).

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS (every block starts with
`cd "$(git rev-parse --show-toplevel)"`). cody names the system when he hands the card over: `restate` (RS-02),
`snc` (Profile A) or `outbox` (OB-02), in that order. Run exactly these steps, in order, and nothing else. Run every
block with the Bash timeout set to 600000 ms, and every block exactly as written: no added pipes, `tail`, `sudo -S`
or `sudo -v`. If a step fails, stop and report the output.

**Time.** One session is about 55 minutes: 5 to 10 minutes of setup and build, the runner's 45 minutes, and the
push. The runner never starts a run that would not end within its 45 minutes. A system needs one or more sessions;
the card is run again for the same system until step 5 prints `DONE`. Expected: restate 1 session if it fails at
2,500 ops/s, else 2 to 3; snc and outbox 2 to 3 each (a confirmation run at a low rate takes up to 13 minutes).

**Safe to stop.** Every finished run is recorded on the data disk as it ends. To stop early (heat), run step 6a,
which ends the run in progress (it is not recorded and runs again next session), then 6b, so the evidence is pushed
before power-off. Nothing has to be cleaned up.

**What runs.** `bench/b2.py` follows the frozen procedure (`bench/results/dc1-trackb/CRITERIA.md`, B2 and Shared):
120 s bisection steps from 2,500 ops/s to 5%, three confirmation runs at the bisected rate, then one recovery run
(`SIGKILL` of every process of the system at 80% of its capacity aimed at 130 s of load, accepted 120 to 140 s; the time to serve again and
the time until all settled; none when no capacity was measured). Each run creates 1M accounts and offers the frozen load shape (8 client threads, depth
1,024) open-loop; the settlement probe and conservation check decide each run. Server on the 8 PILOT-L server
cores, client on the client cores. The first SNC run also takes SNC's 10 s blktrace sample (fails closed without
flush or FUA requests).

**Root.** This user's `sudo` asks for a password, so the only root work, step 2, is one line cody pastes into his own
SSH terminal on the R640. No Claude Code block calls `sudo`.

**Writes.** `/srv/snc-data/dc1-b2-SYSTEM` (kept across sessions, about 1 to 4 GB per run, never deleted), the session
files `/srv/snc-data/dc1-b2-SYSTEM-sTIME.*` from step 2, and the results branch `r640-dc1-b2-SYSTEM`.

## 1. Update and check nothing is running and there is room (Claude Code)
Set `SYS` to the system cody named (`restate`, `snc` or `outbox`) in this and every later block.
```bash
SYS=restate; cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main \
  && git pull --ff-only && git log --oneline -1 && grep -q "TB-B2 rev 5" docs/r640/TB_B2.md && echo "card current"
case "$SYS" in restate|snc|outbox) echo "system $SYS";; *) echo "UNKNOWN SYSTEM";; esac
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|psql|fio|blktrace'
  pgrep -af '^/bin/bash bench/'; pgrep -af '^python3 .*bench/'; } || echo "nothing running"
tail -n 3 "/srv/snc-data/dc1-b2-$SYS/report/status.txt" 2>/dev/null || echo "first session for $SYS"
```
Stop and report if `git status` lists any change, the pull fails, `card current` is missing, the system is unknown,
`/srv/snc-data` is not a mounted device, less than 100 GB is free, anything is running, or the status already shows
`DONE` (nothing is left for this system).

## 2. Root: host settings, blktrace, idle baseline (cody, in his own SSH terminal)
`bench/root_prep.sh` sets the governor and `numa_balancing` (they reset at every reboot), installs `blktrace` if
missing, checks the data device is the Samsung `ARFX3840` SSD, records a 10 s idle baseline and the host settings,
and, for snc, starts the blktrace sampler, which waits for SNC's first run and ends with the session. cody pastes the
line for the system, and types the password only at `sudo`'s own prompt:
```bash
cd /home/solo/SNC-server-OS && sudo bench/root_prep.sh /srv/snc-data/dc1-b2-restate-s
```
```bash
cd /home/solo/SNC-server-OS && sudo bench/root_prep.sh /srv/snc-data/dc1-b2-snc-s SNC
```
```bash
cd /home/solo/SNC-server-OS && sudo bench/root_prep.sh /srv/snc-data/dc1-b2-outbox-s
```
root_prep appends the UTC time to the name and refuses a malformed name or ID, or a sampler already running. It must
end with `ROOT STEP OK, session /srv/snc-data/dc1-b2-SYSTEM-sYYYYMMDDTHHMM`, with `72 performance` and `numa_balancing 0` above it. Then cody tells Claude Code
to go on with step 3.

## 3. Build (Claude Code)
```bash
SYS=restate; cd "$(git rev-parse --show-toplevel)"
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake -U '*LIBPQ*' build > /dev/null && cmake --build build -j 8 --target resp_bench snc_server net_bench && echo "BUILD OK"
test "$SYS" != restate || { bench/restate/build.sh > /srv/snc-data/dc1-b2-restate.build.log 2>&1 && echo "RESTATE BUILD OK"; }
dpkg-query -W -f='${Package} ${Version}\n' postgresql-18 postgresql-client-18 postgresql-18-jit libpq5 libpq-dev
P=$(ls -d /srv/snc-data/dc1-b2-$SYS-s2*.host.txt | sort | tail -n 1); echo "session ${P%.host.txt}"; cat "$P"
```
Stop and report if `BUILD OK` is missing, for restate `RESTATE BUILD OK` is missing, or no session file from step 2
is listed.

## 4. Start the session's runs, detached (Claude Code)
```bash
SYS=restate; cd "$(git rev-parse --show-toplevel)"; P=$(ls -d /srv/snc-data/dc1-b2-$SYS-s2*.host.txt | sort | tail -n 1)
setsid nohup bench/b2.py "$SYS" "/srv/snc-data/dc1-b2-$SYS" --session "${P%.host.txt}" --minutes 45 \
  >> "/srv/snc-data/dc1-b2-$SYS.log" 2>&1 < /dev/null &
sleep 60; tail -n 4 "/srv/snc-data/dc1-b2-$SYS/report/status.txt"
pgrep -af '^python3 bench/b2.py' > /dev/null && echo "runner running" || echo "RUNNER NOT RUNNING"
```
Stop and report if the status shows `INCOMPLETE` or the runner is not running.

Check progress every 10 minutes with this block until the status's last line is a `session exit` line:
```bash
SYS=restate; date -u; tail -n 4 "/srv/snc-data/dc1-b2-$SYS/report/status.txt"; pgrep -a -x 'resp_bench|net_bench' | cut -c1-60
```

## 5. Summary (Claude Code)
```bash
SYS=restate; S=/srv/snc-data/dc1-b2-$SYS; cat "$S/report/status.txt"
grep -q '^DONE' "$S/report/status.txt" && echo "B2 $SYS DONE" || echo "B2 $SYS NOT DONE: another session is needed"
```

## 6a. Make sure nothing runs (Claude Code, a block of its own)
```bash
pkill -f '^python3 bench/b2.py'; sleep 10
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|psql|blktrace'
  pgrep -af '^/bin/bash bench/'; pgrep -af '^python3 .*bench/'; } || echo "nothing running"
```
At a normal end the kill finds nothing. If `blk_sample.sh` or `blktrace` is still listed, they are root's: cody stops
them in his SSH terminal with `sudo pkill -f '^/bin/bash bench/blk_sample.sh'; sudo pkill -x blktrace`.

## 6b. Push the evidence (Claude Code)
```bash
SYS=restate; cd "$(git rev-parse --show-toplevel)"; S=/srv/snc-data/dc1-b2-$SYS; B=r640-dc1-b2-$SYS
OUT=bench/results/dc1-trackb/b2-r640-$SYS; P=$(ls -d /srv/snc-data/dc1-b2-$SYS-s2*.host.txt | sort | tail -n 1)
du -sh "$S"; df -BG --output=avail /srv/snc-data; git fetch origin
BASE=main; git ls-remote --exit-code origin "$B" > /dev/null && BASE="origin/$B"
git checkout -B "$B" "$BASE" && mkdir -p "$OUT" && cp "$S"/report/* "$S/runs.jsonl" "$OUT"/ \
  && cp "${P%.host.txt}.idle.txt" "$OUT/idle-$(basename "${P%.host.txt}").txt" && git add "$OUT" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
     commit -m "dc1 B2 $SYS: session $(basename "${P%.host.txt}")" && git push -u origin "$B" && echo "PUSHED"
git checkout main; git status --short
```
Report to cody: the step-5 output, whether anything was left running, the space left, and whether `PUSHED` was
printed. If it was not, stop: the evidence stays on the data disk and the next session's step 6b pushes it.
Do not interpret the numbers. Do not delete anything under `/srv/snc-data`.
