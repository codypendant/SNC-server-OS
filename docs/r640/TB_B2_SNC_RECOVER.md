# R640 card TB-B2-SR: SNC recovery-only replacement measurement (B2 Session B)

TB-B2-SR rev 3.

**Duration: about 25 minutes, one session.**

**Not authorized to run** until Codex has reviewed the judge fix (PR #240) and its CI is green, the root rule in
`docs/r640/README.md` is on main (PR #241), and cody explicitly authorizes this card (`docs/handoff/TRACK_B_B2_Codex_Results_Review.md`, Session B: conditionally approved).

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS. Run exactly these steps,
in order, every block as written with the Bash timeout set to 600000 ms. If a step fails, stop and report the output.

**What runs.** One SNC recovery measurement at 31,305 ops/s (80% of the accepted capacity 39,132), with the fixed
judge: `bench/b2_recover.py` directly, as the B2 runner calls it (8 server cores, 1M accounts, kill aimed at 130 s of
load, accepted 120 to 140 s, settle bound 600 s), and one more attempt only if the first is invalid, aimed as the
runner would (`b2.kill_create_s`). It is a replacement measurement with its own evidence in
`/srv/snc-data/dc1-b2-snc-recover` and branch `r640-dc1-b2-snc-recover`. The B2 runner is not used. The original SNC
scratch `/srv/snc-data/dc1-b2-snc` is only read (its 17 capacity runs give the kill aim) and is checked unchanged at
the end; its two recovery attempts stay as recorded. No capacity run.

**Safe to stop.** Step 7 kills an attempt in progress and everything it started, as the runner's `kill_tree` does. A
stopped card is not run again without a new revision.

## 1. Update and check (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main \
  && git pull --ff-only && git log --oneline -1 && grep -q "TB-B2-SR rev 3" docs/r640/TB_B2_SNC_RECOVER.md && echo "card current"
grep -q 'rounds > len(ids) // 256 + 1000' bench/durability/snc.py && echo "judge fix present"
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data; env | grep -E '^(B2_|PG_|RESTATE_)' && echo "ENV SET"
ls -d /srv/snc-data/dc1-b2-snc/run01[89]-recover-*
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|psql|fio|blktrace'
  pgrep -af '^/bin/bash bench/'; pgrep -af '^python3 .*bench/'; } || echo "nothing running"
test -e /srv/snc-data/dc1-b2-snc-recover && echo "RECOVER DIR EXISTS" || echo "new recover dir"
python3 -c "import json; r=[json.loads(x) for x in open('/srv/snc-data/dc1-b2-snc/runs.jsonl')]; print(len(r), [x['kind'] for x in r[17:]], [x['verdict'] for x in r[14:17]])"
```
Stop and report if `git status` lists any change, if any of `card current`, `judge fix present`, `nothing running` and
`new recover dir` is missing, if `ENV SET` is printed, if the two original recovery directories (run018, run019) are
not listed, if less than 100 GB is free, or if the last line is not `19 ['recover', 'recover'] ['pass', 'pass', 'pass']`.

## 2. Root: host settings and idle baseline (Claude Code; cody's decision of 2026-12-06, `docs/r640/README.md`)
```bash
cd "$(git rev-parse --show-toplevel)" && sudo -n -l; ls -l bench/root_prep.sh
sudo -n bench/root_prep.sh /srv/snc-data/dc1-b2-snc-recover-s
```
It must end with `ROOT STEP OK, session /srv/snc-data/dc1-b2-snc-recover-s...`, with `72 performance` and
`numa_balancing 0` above it.

## 3. Build, identity, manifest of the original (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; R=/srv/snc-data/dc1-b2-snc-recover
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake -U '*LIBPQ*' build > /dev/null && cmake --build build -j 8 --target resp_bench snc_server net_bench && echo "BUILD OK"
mkdir "$R" && python3 bench/b2_snc.py --identity 833ef22 > "$R/identity.json" && echo "IDENTITY OK"
{ sudo -n -l; ls -l bench/root_prep.sh; } > "$R/sudo.txt" 2>&1
sha256sum bench/durability/snc.py bench/b2_recover.py > "$R/scripts.sha256"; O=/srv/snc-data/dc1-b2-snc/report
cp "$(ls "$O"/identity-*.json | sort | tail -n 1)" "$R/original-identity.json"
python3 -c "import json; a=json.load(open('$R/original-identity.json')); b=json.load(open('$R/identity.json')); print('same as original:', {k: a.get(k) == b.get(k) for k in ('snc_server sha256', 'net_bench sha256', 'profile A', 'bench/b2.py', 'bench/b2_snc.py', 'bench/pilot_plan.json')})"
git diff --stat "$(python3 -c "import json; print(json.load(open('$R/original-identity.json'))['commit'])")" HEAD -- bench/b2.py bench/b2_snc.py bench/b2_recover.py bench/durability/snc.py bench/pilot_plan.json
(cd /srv/snc-data/dc1-b2-snc && find runs.jsonl report run018-recover-* run019-recover-* -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum) > "$R/original.manifest" && wc -l < "$R/original.manifest"
P=$(ls -d /srv/snc-data/dc1-b2-snc-recover-s2*.host.txt | sort | tail -n 1); echo "session ${P%.host.txt}"; cat "$P"
```
Stop and report if `BUILD OK` or `IDENTITY OK` is missing, no session file is listed, any `same as original` value is
`False`, or the diff lists any file other than `bench/durability/snc.py`.

## 4. Attempt 1, detached (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; R=/srv/snc-data/dc1-b2-snc-recover
A=$(python3 -c "import json,sys; sys.path.insert(0,'bench'); import b2; print(b2.kill_create_s([json.loads(x) for x in open('/srv/snc-data/dc1-b2-snc/runs.jsonl')][:17]))")
echo "aim $A"; mkdir -p "$R/a1/mnt"
DLW_MNT="$R/a1/mnt" setsid nohup bash -c "test -n '$A' || { echo 'exit 9 (no aim)'; exit 9; }; taskset -c 2,4,6,8,10,12,14,16 python3 bench/b2_recover.py snc $R/a1 31305 $A; echo \"exit \$?\"" > "$R/a1.txt" 2>&1 < /dev/null &
sleep 300; tail -n 3 "$R/a1.txt"
```
Repeat this block every 2 minutes until `a1.txt` ends with an `exit` line:
```bash
date -u; tail -n 3 /srv/snc-data/dc1-b2-snc-recover/a1.txt
```

## 5. Attempt 2, only if attempt 1 is invalid (Claude Code)
Run this step only if attempt 1 is invalid as the runner judges it: it ended `exit 2`, or its first line starting
`{"recovery"` is missing or has `"recovery": null`. If it ended `exit 0`, or any other way with a non-null recovery
line, skip it. The guard below applies the same rule and launches nothing otherwise.
```bash
cd "$(git rev-parse --show-toplevel)"; R=/srv/snc-data/dc1-b2-snc-recover; A=
grep -q '^exit' "$R/a1.txt" && python3 -c "import json,sys; L=open('$R/a1.txt').read().splitlines(); r=json.loads(next((x for x in L if x.startswith('{\"recovery\"')), '{\"recovery\": null}')); sys.exit(0 if 'exit 2' in L or not r.get('recovery') else 1)" && A=$(python3 -c "import json,sys; sys.path.insert(0,'bench'); import b2; r=[json.loads(x) for x in open('/srv/snc-data/dc1-b2-snc/runs.jsonl')][:17]; m=[json.loads(x) for x in open('$R/a1.txt') if x.startswith('{\"recovery\"')]; print(b2.kill_create_s(r + [dict(m[0], kind='recover')] if m else r))") \
  && echo "aim $A" && mkdir -p "$R/a2/mnt"
if test -n "$A"; then DLW_MNT="$R/a2/mnt" setsid nohup bash -c "test -n '$A' || { echo 'exit 9 (no aim)'; exit 9; }; taskset -c 2,4,6,8,10,12,14,16 python3 bench/b2_recover.py snc $R/a2 31305 $A; echo \"exit \$?\"" > "$R/a2.txt" 2>&1 < /dev/null & fi
test -n "$A" && sleep 300; tail -n 3 "$R/a2.txt" 2>/dev/null || echo "no attempt 2"
```
Repeat `date -u; tail -n 3 /srv/snc-data/dc1-b2-snc-recover/a2.txt` every 2 minutes until it ends with an `exit` line.

## 6. Summary, and the original unchanged (Claude Code)
```bash
R=/srv/snc-data/dc1-b2-snc-recover; for a in a1 a2; do test -f "$R/$a.txt" && { echo "== $a"; grep -a '^{\|^exit' "$R/$a.txt"; }; done
(cd /srv/snc-data/dc1-b2-snc && sha256sum --quiet -c "$R/original.manifest" \
  && find runs.jsonl report run018-recover-* run019-recover-* -type f | LC_ALL=C sort | cmp -s - <(cut -c 67- "$R/original.manifest")) \
  && echo "ORIGINAL UNCHANGED" || echo "ORIGINAL CHANGED"
```

## 7. Make sure nothing runs (Claude Code, a block of its own)
```bash
cd "$(git rev-parse --show-toplevel)"; python3 -c "import subprocess,sys; sys.path.insert(0,'bench'); import b2; [b2.kill_tree(int(p)) for p in subprocess.run(['pgrep','-f','^python3 bench/b2_recover.py'],capture_output=True,text=True).stdout.split()]"; sleep 10
{ pgrep -a -x 'snc_server|net_bench|resp_bench'; pgrep -af '^python3 .*bench/'; } || echo "nothing running"
```

## 8. Push the evidence (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; R=/srv/snc-data/dc1-b2-snc-recover; B=r640-dc1-b2-snc-recover
OUT=bench/results/dc1-trackb/b2-r640-snc-recover; P=$(ls -d /srv/snc-data/dc1-b2-snc-recover-s2*.host.txt | sort | tail -n 1)
git fetch origin && git checkout -B "$B" origin/main && mkdir -p "$OUT" \
  && cp "$R"/a*.txt "$R"/identity.json "$R"/original-identity.json "$R"/scripts.sha256 "$R"/sudo.txt "$R"/original.manifest "$P" "$OUT"/ \
  && cp "${P%.host.txt}.idle.txt" "$OUT/idle-$(basename "${P%.host.txt}").txt" \
  && for a in a1 a2; do test ! -d "$R/$a" || { for f in server.log load.txt; do test ! -f "$R/$a/$f" || cp "$R/$a/$f" "$OUT/$a.$f"; done
       test ! -f "$R/$a/acks" || (cd "$R/$a" && sha256sum acks && wc -l acks) > "$OUT/$a.acks.txt"; }; done \
  && git add "$OUT" && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
     commit -m "dc1 B2 snc recovery replacement measurement: $(basename "${P%.host.txt}")" && git push -u origin "$B" && echo "PUSHED"
git checkout main; git status --short
```
Report to cody: the step-6 output, whether step 7 found anything running, and whether `PUSHED` was printed. Do not
interpret the numbers. Do not delete anything under `/srv/snc-data`.
