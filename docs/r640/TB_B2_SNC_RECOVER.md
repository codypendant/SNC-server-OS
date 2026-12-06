# R640 card TB-B2-SR: SNC B2 recovery run again, after the judge fix

TB-B2-SR rev 1.

**Duration: about 25 minutes, one session.**

**Not authorized to run.** It runs only after Codex accepts that the two SNC recovery runs of 2026-12-06 (judge
stopped after 1,000 read chunks, `bench/results/dc1-trackb/B2_SNC_RESULT.md`) are harness-invalid, and cody explicitly
authorizes this card.

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS. Run exactly these steps,
in order, every block as written with the Bash timeout set to 600000 ms: no added pipes, `tail`, `sudo -S` or
`sudo -v`. If a step fails, stop and report the output.

**What runs.** `bench/b2.py snc` unchanged, on a new scratch `/srv/snc-data/dc1-b2-snc-r` whose `runs.jsonl` holds
only the 17 capacity runs (bisection and confirmation) of `/srv/snc-data/dc1-b2-snc`. The runner resumes from them:
capacity 39,132 ops/s, so it makes the one recovery run at 31,305 ops/s (kill aimed at 130 s, accepted 120 to 140 s,
one retry), with the fixed judge. Nothing under `/srv/snc-data/dc1-b2-snc` is changed or deleted.

**Safe to stop.** Step 6a ends a run in progress (it is not recorded); the card can then be run again from step 1
and goes on from the recorded runs.

## 1. Update and check (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main \
  && git pull --ff-only && git log --oneline -1 && grep -q "TB-B2-SR rev 1" docs/r640/TB_B2_SNC_RECOVER.md && echo "card current"
grep -q 'rounds > len(ids) // 256 + 1000' bench/durability/snc.py && echo "judge fix present"
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|psql|fio|blktrace'
  pgrep -af '^/bin/bash bench/'; pgrep -af '^python3 .*bench/'; } || echo "nothing running"
R=/srv/snc-data/dc1-b2-snc-r; test -e $R && { head -n 17 $R/runs.jsonl | cmp - <(head -n 17 /srv/snc-data/dc1-b2-snc/runs.jsonl) && echo "scratch from an earlier try" || echo "SCRATCH DIFFERS"; } || echo "new scratch"
tail -n 3 $R/report/status.txt 2>/dev/null
python3 -c "import json; r=[json.loads(x) for x in open('/srv/snc-data/dc1-b2-snc/runs.jsonl')]; print(len(r), [x['kind'] for x in r[17:]], [x['verdict'] for x in r[15:17]])"
```
Stop and report if `git status` lists any change, unless `card current`, `judge fix present`, `nothing running` and
`new scratch` or `scratch from an earlier try` are printed, at least 100 GB is free, and the python line is
`19 ['recover', 'recover'] ['pass', 'pass']`. Stop also if the status already shows `DONE`.

## 2. Root (cody, in his own SSH terminal)
```bash
cd /home/solo/SNC-server-OS && sudo bench/root_prep.sh /srv/snc-data/dc1-b2-snc-r-s
```
It must end with `ROOT STEP OK, session /srv/snc-data/dc1-b2-snc-r-s...`, with `72 performance` and
`numa_balancing 0` above it. No blktrace sampler: SNC's sample is already recorded. Then cody tells Claude Code to go
on with step 3.

## 3. Build (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake -U '*LIBPQ*' build > /dev/null && cmake --build build -j 8 --target resp_bench snc_server net_bench && echo "BUILD OK"
P=$(ls -d /srv/snc-data/dc1-b2-snc-r-s2*.host.txt | sort | tail -n 1); echo "session ${P%.host.txt}"; cat "$P"
```
Stop and report if `BUILD OK` is missing or no session file is listed.

## 4. Start the recovery, detached (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; P=$(ls -d /srv/snc-data/dc1-b2-snc-r-s2*.host.txt | sort | tail -n 1)
test -e /srv/snc-data/dc1-b2-snc-r || { mkdir /srv/snc-data/dc1-b2-snc-r && head -n 17 /srv/snc-data/dc1-b2-snc/runs.jsonl > /srv/snc-data/dc1-b2-snc-r/runs.jsonl; }
test "$(head -n 17 /srv/snc-data/dc1-b2-snc-r/runs.jsonl | wc -l)" = 17 && setsid nohup bench/b2.py snc /srv/snc-data/dc1-b2-snc-r --session "${P%.host.txt}" --minutes 45 \
  >> /srv/snc-data/dc1-b2-snc-r.log 2>&1 < /dev/null &
sleep 60; tail -n 4 /srv/snc-data/dc1-b2-snc-r/report/status.txt
pgrep -af '^python3 bench/b2.py' > /dev/null && echo "runner running" || echo "RUNNER NOT RUNNING"
```
Stop and report if the status shows `INCOMPLETE` or the runner is not running. Check every 5 minutes with this block
until the status's last line is a `session exit` line (about 5 to 10 minutes):
```bash
date -u; tail -n 4 /srv/snc-data/dc1-b2-snc-r/report/status.txt
```

## 5. Summary (Claude Code)
```bash
cat /srv/snc-data/dc1-b2-snc-r/report/status.txt
```

## 6a. Make sure nothing runs (Claude Code, a block of its own)
```bash
pkill -f '^python3 bench/b2.py'; sleep 10
{ pgrep -a -x 'snc_server|net_bench|resp_bench'; pgrep -af '^python3 .*bench/'; } || echo "nothing running"
```

## 6b. Push the evidence (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; S=/srv/snc-data/dc1-b2-snc-r; B=r640-dc1-b2-snc-recover
OUT=bench/results/dc1-trackb/b2-r640-snc-recover; P=$(ls -d /srv/snc-data/dc1-b2-snc-r-s2*.host.txt | sort | tail -n 1)
git fetch origin; BASE=origin/main; git ls-remote --exit-code origin "$B" > /dev/null && BASE="origin/$B"
git checkout -B "$B" "$BASE" && mkdir -p "$OUT" && cp "$S"/report/* "$S/runs.jsonl" "$OUT"/ \
  && cp "${P%.host.txt}.idle.txt" "$OUT/idle-$(basename "${P%.host.txt}").txt" && git add "$OUT" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
     commit -m "dc1 B2 snc recovery: session $(basename "${P%.host.txt}")" && git push -u origin "$B" && echo "PUSHED"
git checkout main; git status --short
```
Report to cody: the step-5 output, whether 6a found anything running, and whether `PUSHED` was printed. Do not
interpret the numbers. Do not delete anything under `/srv/snc-data`.
