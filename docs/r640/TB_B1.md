# R640 card TB-B1: B1 capacity at SLO, one session of one search

TB-B1 rev 3. Rev 3 applies amendment A3 (cody, 2026-12-11; probe minimums 527 and 2,836). Rev 2 set
PostgreSQL's configuration to PG-11 (TB-S3, accepted by Codex on 2026-12-11), added the frozen probe-validity checks
and recorded the Zipf point as unavailable.

**Duration: about 55 minutes per session. There are four searches (SNC and PostgreSQL, each at the 0% and 20%
transfer points), each needing about two sessions.**

**Approved by Codex on 2026-12-11** (PR #252, merged d0f7369; `docs/handoff/TRACK_B_B1_Codex_Final_Review.md`).
**It runs only after cody's explicit go**, and only for the search cody names when he hands it over. Order: `snc-0`,
`snc-20`, `postgres-0`, `postgres-20`, each to `DONE` before the next.

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS (every block starts with
`cd "$(git rev-parse --show-toplevel)"`). When cody hands the card over, he names the search:
- `snc-0` and `snc-20`: SNC Profile A at 0% and 20% transfers;
- `postgres-0` and `postgres-20`: PostgreSQL with PG-11 (`tuning.json`, `postgres-b1`).

The non-gating Zipf 0.99 point is not run: `resp_bench` has no Zipf option and the clients are pinned at the freeze,
so PostgreSQL cannot run it. It is recorded as unavailable, with no comparative result.

Run exactly these steps, in order, and nothing else. Run every block with the Bash timeout set to 600000 ms, exactly
as written. If a step says stop, stop and report the output.

**What runs.** `bench/b1.py` applies the frozen procedure (`bench/results/dc1-trackb/CRITERIA.md`, B1 and Shared):
- 120 s bisection steps from 2,500 ops/s down to 5% resolution, then three confirmation runs.
- A run passes iff all of these hold:
  - read and deposit p99 are each at most 1 ms;
  - there are no errors, and rejections are at most 0.1%;
  - the backlog is within 8,192;
  - the run drained;
  - the conservation check passed;
  - at 20% transfers only, settlement probes (2 ms SLO, 200 µs grace) miss at most 1%.
- At 20% transfers a run is invalid (rerun once) if more than 1% of probes were skipped, probe reads are more than
  5% away from 0.2% of offered operations, or it has fewer than 527 probes at a bisection step or 2,836 at a
  confirmation run (amendment A3, `docs/handoff/TRACK_B_B1_Owner_Amendment_A3.md`).
- Each run creates 1M accounts and offers the frozen load shape open-loop: 8 client threads, depth 1,024.
- The server runs on the 8 PILOT-L server cores, the client on the client cores.
- There is no recovery run in B1.
- SNC's blktrace gate was met in B2 (same Profile A and binaries). PostgreSQL's comes from TB-S3.

**Root.** Under cody's decision of 2026-12-06 (`docs/r640/README.md`, Root), step 2 runs with `sudo -n`.

**Safe to stop.** Every finished run is recorded on the data disk as it ends. To stop early, run step 6a, which
ends the run in progress (that run is not recorded and runs again next session), then 6b.

**Writes.**
- `/srv/snc-data/dc1-b1-SEARCH`, kept across sessions and never deleted;
- the session files `/srv/snc-data/dc1-b1-SEARCH-sTIME.*`;
- the results branch `r640-dc1-b1-SEARCH`.

## 1. Update and check nothing is running and there is room (Claude Code)
Set `X` to the search cody named in this and every later block.
```bash
X=snc-0; cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main \
  && git pull --ff-only && git log --oneline -1 && grep -q "TB-B1 rev 3" docs/r640/TB_B1.md && echo "card current"
case "$X" in snc-0|snc-20|postgres-0|postgres-20) echo "search $X";; *) echo "STOP: unknown search";; esac
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|psql|fio|blktrace'
  pgrep -af '^/bin/bash bench/'; pgrep -af '^python3 .*bench/'; } || echo "nothing running"
tail -n 3 "/srv/snc-data/dc1-b1-$X/report/status.txt" 2>/dev/null || echo "first session for $X"
```
Stop and report if any of these happen:
- `git status` lists any change, or the pull fails;
- `card current` is missing;
- a `STOP` line is printed;
- `/srv/snc-data` is not a mounted device, or less than 100 GB is free;
- anything is running;
- the status already shows `DONE`.

## 2. Root: host settings and idle baseline (Claude Code, `sudo -n`)
```bash
X=snc-0; cd "$(git rev-parse --show-toplevel)"; { sudo -n -l; ls -l bench/root_prep.sh; } > /srv/snc-data/dc1-b1-$X.sudo.txt 2>&1
sudo -n bench/root_prep.sh /srv/snc-data/dc1-b1-$X-s
```
It must end with `ROOT STEP OK, session /srv/snc-data/dc1-b1-SEARCH-sYYYYMMDDTHHMM`, with `72 performance` and
`numa_balancing 0` above it. Stop and report otherwise.

## 3. Build (Claude Code)
```bash
X=snc-0; cd "$(git rev-parse --show-toplevel)"
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake -U '*LIBPQ*' build > /dev/null && cmake --build build -j 8 --target resp_bench snc_server net_bench && echo "BUILD OK"
dpkg-query -W -f='${Package} ${Version}\n' postgresql-18 postgresql-client-18 postgresql-18-jit libpq5 libpq-dev
P=$(ls -d /srv/snc-data/dc1-b1-$X-s2*.host.txt | sort | tail -n 1); echo "session ${P%.host.txt}"; cat "$P"
```
Stop and report if `BUILD OK` is missing or no session file from step 2 is listed.

## 4. Start the session's runs, detached (Claude Code)
```bash
X=snc-0; CFG=$([ "${X%-*}" = postgres ] && echo PG-11); cd "$(git rev-parse --show-toplevel)"; P=$(ls -d /srv/snc-data/dc1-b1-$X-s2*.host.txt | sort | tail -n 1)
setsid nohup bench/b1.py "${X%-*}" "${X##*-}" "/srv/snc-data/dc1-b1-$X" --session "${P%.host.txt}" --minutes 45 \
  ${CFG:+--config "$CFG"} >> "/srv/snc-data/dc1-b1-$X.log" 2>&1 < /dev/null &
sleep 60; tail -n 4 "/srv/snc-data/dc1-b1-$X/report/status.txt"
pgrep -af '^python3 bench/b1.py' > /dev/null && echo "runner running" || echo "RUNNER NOT RUNNING"
```
Stop and report if the status shows `INCOMPLETE` or the runner is not running.

Then repeat this block every 10 minutes until the status's last line is a `session exit` line. If the harness blocks
a long `sleep`, poll from a monitor instead; the runner is detached and times itself:
```bash
X=snc-0; date -u; tail -n 4 "/srv/snc-data/dc1-b1-$X/report/status.txt"; pgrep -a -x 'resp_bench|net_bench' | cut -c1-60
```

## 5. Summary (Claude Code)
```bash
X=snc-0; S=/srv/snc-data/dc1-b1-$X; cat "$S/report/status.txt"
grep -q '^DONE' "$S/report/status.txt" && echo "B1 $X DONE" || echo "B1 $X NOT DONE: another session is needed"
```

## 6a. Make sure nothing runs (Claude Code, a block of its own)
```bash
pkill -f '^python3 bench/b1.py'; sleep 10
{ pgrep -a -x 'snc_server|net_bench|resp_bench|postgres|psql|blktrace'
  pgrep -af '^/bin/bash bench/'; pgrep -af '^python3 .*bench/'; } || echo "nothing running"
```

## 6b. Push the evidence (Claude Code)
```bash
X=snc-0; cd "$(git rev-parse --show-toplevel)"; S=/srv/snc-data/dc1-b1-$X; B=r640-dc1-b1-$X
OUT=bench/results/dc1-trackb/b1-r640-$X; P=$(ls -d /srv/snc-data/dc1-b1-$X-s2*.host.txt | sort | tail -n 1)
du -sh "$S"; df -BG --output=avail /srv/snc-data; git fetch origin
BASE=main; git ls-remote --exit-code origin "$B" > /dev/null && BASE="origin/$B"
git checkout -B "$B" "$BASE" && mkdir -p "$OUT" && cp "$S"/report/* "$S/runs.jsonl" "$OUT"/ \
  && cp "${P%.host.txt}.idle.txt" "$OUT/idle-$(basename "${P%.host.txt}").txt" \
  && cp "/srv/snc-data/dc1-b1-$X.sudo.txt" "$OUT/sudo.txt" && git add "$OUT" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
     commit -m "dc1 B1 $X: session $(basename "${P%.host.txt}")" && git push -u origin "$B" \
  && git ls-remote origin "$B" && echo "PUSHED"
git checkout main; git status --short
```
Report to cody: the step-5 output, whether anything was left running, the space left, and whether `PUSHED` was
printed. If it was not, stop: the evidence stays on the data disk and the next session's step 6b pushes it.
Do not interpret the numbers. Do not delete anything under `/srv/snc-data`.
