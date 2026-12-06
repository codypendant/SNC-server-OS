# R640 card TB-B2-SR: SNC recovery-only replacement measurement (B2 Session B)

TB-B2-SR rev 1.

**Duration: about 25 minutes, one session.**

**Not authorized to run** until Codex has reviewed the judge fix (PR #240) and its CI is green, and cody explicitly
authorizes this card (`docs/handoff/TRACK_B_B2_Codex_Results_Review.md`, Session B: conditionally approved).

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS. Run exactly these steps,
in order, every block as written with the Bash timeout set to 600000 ms. If a step fails, stop and report the output.

**What runs.** One SNC recovery measurement at 31,305 ops/s (80% of the accepted capacity 39,132), with the fixed
judge: `bench/b2_recover.py` directly, as the B2 runner calls it (8 server cores, 1M accounts, kill aimed at 130 s of
load, accepted 120 to 140 s, settle bound 600 s), and one more attempt only if the first is invalid, aimed as the
runner would (`b2.kill_create_s`). It is a replacement measurement with its own evidence in
`/srv/snc-data/dc1-b2-snc-recover` and branch `r640-dc1-b2-snc-recover`. The B2 runner is not used. The original SNC
scratch `/srv/snc-data/dc1-b2-snc` is only read (its 17 capacity runs give the kill aim) and is checked unchanged at
the end; its two recovery attempts stay as recorded. No capacity run.

**Safe to stop.** Step 7 ends an attempt in progress. A stopped card is not run again without a new revision.

## 1. Update and check (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main \
  && git pull --ff-only && git log --oneline -1 && grep -q "TB-B2-SR rev 1" docs/r640/TB_B2_SNC_RECOVER.md && echo "card current"
grep -q 'rounds > len(ids) // 256 + 1000' bench/durability/snc.py && echo "judge fix present"
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|psql|fio|blktrace'
  pgrep -af '^/bin/bash bench/'; pgrep -af '^python3 .*bench/'; } || echo "nothing running"
test -e /srv/snc-data/dc1-b2-snc-recover && echo "RECOVER DIR EXISTS" || echo "new recover dir"
python3 -c "import json; r=[json.loads(x) for x in open('/srv/snc-data/dc1-b2-snc/runs.jsonl')]; print(len(r), [x['kind'] for x in r[17:]], [x['verdict'] for x in r[14:17]])"
```
Stop and report if `git status` lists any change, unless `card current`, `judge fix present`, `nothing running` and
`new recover dir` are printed, at least 100 GB is free, and the last line is
`19 ['recover', 'recover'] ['pass', 'pass', 'pass']`.

## 2. Root: host settings and idle baseline (Claude Code; cody's decision of 2026-12-06, `docs/r640/README.md`)
```bash
cd "$(git rev-parse --show-toplevel)" && sudo -n bench/root_prep.sh /srv/snc-data/dc1-b2-snc-recover-s
```
It must end with `ROOT STEP OK, session /srv/snc-data/dc1-b2-snc-recover-s...`, with `72 performance` and
`numa_balancing 0` above it.

## 3. Build, identity, manifest of the original (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; R=/srv/snc-data/dc1-b2-snc-recover
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake -U '*LIBPQ*' build > /dev/null && cmake --build build -j 8 --target resp_bench snc_server net_bench && echo "BUILD OK"
mkdir "$R" && python3 bench/b2_snc.py --identity 833ef22 > "$R/identity.json" && echo "IDENTITY OK"
(cd /srv/snc-data/dc1-b2-snc && sha256sum runs.jsonl report/status.txt) > "$R/original.manifest" && cat "$R/original.manifest"
P=$(ls -d /srv/snc-data/dc1-b2-snc-recover-s2*.host.txt | sort | tail -n 1); echo "session ${P%.host.txt}"; cat "$P"
```
Stop and report if `BUILD OK` or `IDENTITY OK` is missing or no session file is listed.

## 4. Attempt 1, detached (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; R=/srv/snc-data/dc1-b2-snc-recover
A=$(python3 -c "import json,sys; sys.path.insert(0,'bench'); import b2; print(b2.kill_create_s([json.loads(x) for x in open('/srv/snc-data/dc1-b2-snc/runs.jsonl')][:17]))")
echo "aim $A"; mkdir -p "$R/a1/mnt" && DLW_MNT="$R/a1/mnt" setsid nohup bash -c \
  "taskset -c 2,4,6,8,10,12,14,16 python3 bench/b2_recover.py snc $R/a1 31305 $A; echo \"exit \$?\"" > "$R/a1.txt" 2>&1 < /dev/null &
sleep 300; tail -n 3 "$R/a1.txt"
```
Repeat this block every 2 minutes until `a1.txt` ends with an `exit` line:
```bash
date -u; tail -n 3 /srv/snc-data/dc1-b2-snc-recover/a1.txt
```

## 5. Attempt 2, only if attempt 1 ended `exit 2` (Claude Code)
Skip this step if attempt 1 ended `exit 0` or `exit 1`.
```bash
cd "$(git rev-parse --show-toplevel)"; R=/srv/snc-data/dc1-b2-snc-recover
grep -qx 'exit 2' "$R/a1.txt" && A=$(python3 -c "import json,sys; sys.path.insert(0,'bench'); import b2; r=[json.loads(x) for x in open('/srv/snc-data/dc1-b2-snc/runs.jsonl')][:17]; m=[json.loads(x) for x in open('$R/a1.txt') if x.startswith('{\"recovery\"')]; print(b2.kill_create_s(r + [dict(m[0], kind='recover')] if m else r))") \
  && echo "aim $A" && mkdir -p "$R/a2/mnt" && DLW_MNT="$R/a2/mnt" setsid nohup bash -c \
  "taskset -c 2,4,6,8,10,12,14,16 python3 bench/b2_recover.py snc $R/a2 31305 $A; echo \"exit \$?\"" > "$R/a2.txt" 2>&1 < /dev/null &
sleep 300; tail -n 3 "$R/a2.txt"
```
Repeat `date -u; tail -n 3 /srv/snc-data/dc1-b2-snc-recover/a2.txt` every 2 minutes until it ends with an `exit` line.

## 6. Summary, and the original unchanged (Claude Code)
```bash
R=/srv/snc-data/dc1-b2-snc-recover; for a in a1 a2; do test -f "$R/$a.txt" && { echo "== $a"; grep -a '^{\|^exit' "$R/$a.txt"; }; done
(cd /srv/snc-data/dc1-b2-snc && sha256sum --quiet -c "$R/original.manifest") && echo "ORIGINAL UNCHANGED" || echo "ORIGINAL CHANGED"
```

## 7. Make sure nothing runs (Claude Code, a block of its own)
```bash
pkill -f '^python3 bench/b2_recover.py'; sleep 10
{ pgrep -a -x 'snc_server|net_bench|resp_bench'; pgrep -af '^python3 .*bench/'; } || echo "nothing running"
```

## 8. Push the evidence (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; R=/srv/snc-data/dc1-b2-snc-recover; B=r640-dc1-b2-snc-recover
OUT=bench/results/dc1-trackb/b2-r640-snc-recover; P=$(ls -d /srv/snc-data/dc1-b2-snc-recover-s2*.host.txt | sort | tail -n 1)
git fetch origin && git checkout -B "$B" origin/main && mkdir -p "$OUT" \
  && cp "$R"/a*.txt "$R"/identity.json "$R"/original.manifest "$P" "$OUT"/ \
  && cp "${P%.host.txt}.idle.txt" "$OUT/idle-$(basename "${P%.host.txt}").txt" \
  && for a in a1 a2; do test ! -f "$R/$a/server.log" || cp "$R/$a/server.log" "$OUT/$a.server.log"; done \
  && git add "$OUT" && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
     commit -m "dc1 B2 snc recovery replacement measurement: $(basename "${P%.host.txt}")" && git push -u origin "$B" && echo "PUSHED"
git checkout main; git status --short
```
Report to cody: the step-6 output, whether step 7 found anything running, and whether `PUSHED` was printed. Do not
interpret the numbers. Do not delete anything under `/srv/snc-data`.
