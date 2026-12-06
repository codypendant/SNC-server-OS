# R640 card TB-B2-SR: SNC recovery-only replacement measurement (B2 Session B)

TB-B2-SR rev 5.

**Duration: about 25 minutes, one session.**

**Not authorized to run** until Codex has reviewed this corrected card and cody gives the final go
(`docs/handoff/TRACK_B_B2_Codex_PR240_Review.md`; `docs/handoff/TRACK_B_B2_Codex_Results_Review.md`, Session B).

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS. Run exactly these steps,
in order, every block as written with the Bash timeout set to 600000 ms. If a step fails, stop and report the output.
From step 3 on, every check ends its block with `STOP: ...` and exit status 1, and each later step refuses to start
unless the step it depends on wrote its gate file (`step3.ok`, `step6.ok`); nothing is published after a failed check.

**What runs.** One SNC recovery measurement at 31,305 ops/s (80% of the accepted capacity 39,132), with the fixed
judge: `bench/b2_recover.py` directly, as the B2 runner calls it (8 server cores, 1M accounts, kill aimed at 130 s of
load, accepted 120 to 140 s, settle bound 600 s), and one more attempt only if the first is invalid, aimed as the
runner would (`b2.kill_create_s`). It is a replacement measurement with its own evidence in
`/srv/snc-data/dc1-b2-snc-recover` and branch `r640-dc1-b2-snc-recover`. The B2 runner is not used. The original SNC
scratch `/srv/snc-data/dc1-b2-snc` is only read (its 17 capacity runs give the kill aim) and is checked unchanged at
the end; its two recovery attempts stay as recorded. No capacity run.

**Raw evidence.** Each attempt's ack log and server data directory (the state the judge read once the server
stopped) stay on the R640, and step 8 pushes their sha256 manifest. Archiving the raw files off the host is the
end-of-campaign step in `docs/r640/README.md`; no large raw files go into the repository.

**Safe to stop.** Step 7 kills an attempt in progress and everything it started, as the runner's `kill_tree` does. A
stopped card is not run again without a new revision.

## 1. Update and check (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main \
  && git pull --ff-only && git log --oneline -1 && grep -q "TB-B2-SR rev 5" docs/r640/TB_B2_SNC_RECOVER.md && echo "card current"
grep -q 'rounds > len(ids) // 256 + 1000' bench/durability/snc.py && echo "judge fix present"
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data; env | grep -E '^(B2_|PG_|RESTATE_)' && echo "ENV SET"
ls -d /srv/snc-data/dc1-b2-snc/run01[89]-recover-*
X=$({ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|psql|fio|blktrace'
  pgrep -af '^/bin/bash bench/'; pgrep -af '^python3 .*bench/'; }); [ -z "$X" ] && echo "nothing running" || echo "$X"
du -sh /srv/snc-data/dc1-b2-snc/runs.jsonl /srv/snc-data/dc1-b2-snc/report /srv/snc-data/dc1-b2-snc/run01[89]-recover-*
test -e /srv/snc-data/dc1-b2-snc-recover && echo "RECOVER DIR EXISTS" || echo "new recover dir"
python3 -c "import json; r=[json.loads(x) for x in open('/srv/snc-data/dc1-b2-snc/runs.jsonl')]; print(len(r), [x['kind'] for x in r[17:]], [x['verdict'] for x in r[14:17]])"
```
Stop and report if `git status` lists any change, if any of `card current`, `judge fix present`, `nothing running` and
`new recover dir` is missing, if `ENV SET` is printed, if the two original recovery directories (run018, run019) are
not listed or together hold more than 100 GB, if less than 100 GB is free, or if the last line is not
`19 ['recover', 'recover'] ['pass', 'pass', 'pass']`.

## 2. Root: host settings and idle baseline (Claude Code; cody's decision of 2026-12-06, `docs/r640/README.md`)
```bash
cd "$(git rev-parse --show-toplevel)" && sudo -n -l; ls -l bench/root_prep.sh
sudo -n bench/root_prep.sh /srv/snc-data/dc1-b2-snc-recover-s
```
It must end with `ROOT STEP OK, session /srv/snc-data/dc1-b2-snc-recover-s...`, with `72 performance` and
`numa_balancing 0` above it.

## 3. Build, identity, manifest of the original (Claude Code)
Step 3 creates the recovery directory first, so a stopped step 3 is not run again without a new revision.
```bash
cd "$(git rev-parse --show-toplevel)" || exit 1; set -o pipefail; stop() { echo "STOP: $*"; exit 1; }
R=/srv/snc-data/dc1-b2-snc-recover; O=/srv/snc-data/dc1-b2-snc
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo || stop "cmake configure"
cmake -U '*LIBPQ*' build > /dev/null && cmake --build build -j 8 --target resp_bench snc_server net_bench || stop "build"
mkdir "$R" || stop "cannot create $R"
python3 bench/b2_snc.py --identity 833ef22 > "$R/identity.json" || stop "identity check failed: $(cat "$R/identity.json")"
{ sudo -n -l; ls -l bench/root_prep.sh; } > "$R/sudo.txt" 2>&1
sha256sum bench/durability/snc.py bench/b2_recover.py bench/b2.py bench/pilot.py bench/s6.py > "$R/scripts.sha256" || stop "script hashes"
cp "$(ls "$O"/report/identity-*.json | LC_ALL=C sort | tail -n 1)" "$R/original-identity.json" || stop "original identity"
python3 -c "
import json, sys
a, b = (json.load(open(f)) for f in sys.argv[1:])
keys = ('snc_server sha256', 'net_bench sha256', 'profile A', 'bench/b2.py', 'bench/b2_snc.py', 'bench/pilot_plan.json')
bad = [k for k in keys if a.get(k) is None or a.get(k) != b.get(k)] + [k for k in ('changed since freeze', 'dirty') if b.get(k)]
print('identity differs:', bad) if bad else print('identity same as original:', ', '.join(keys))
sys.exit(1 if bad else 0)" "$R/original-identity.json" "$R/identity.json" || stop "identity differs from the original"
C=$(python3 -c "import json, sys; print(json.load(open(sys.argv[1]))['commit'])" "$R/original-identity.json") || stop "original commit"
D=$(git diff --name-only "$C" HEAD -- src include tools CMakeLists.txt bench/net_bench.cpp bench/resp_bench.cpp ':(glob)bench/*.h' \
  bench/b2.py bench/b2_snc.py bench/b2_recover.py bench/durability bench/pilot.py bench/pilot_plan.json bench/s6.py \
  bench/profile_check.py bench/root_prep.sh) || stop "source diff"
test "$D" = bench/durability/snc.py || stop "source changes other than bench/durability/snc.py since $C: $D"
(cd "$O" && find runs.jsonl report run018-recover-* run019-recover-* -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum) \
  > "$R/original.manifest" && test -s "$R/original.manifest" || stop "manifest of the original"
P=$(ls -d /srv/snc-data/dc1-b2-snc-recover-s2*.host.txt | LC_ALL=C sort | tail -n 1) && test -f "${P%.host.txt}.idle.txt" || stop "no session files"
grep -qx ' *72 performance' "$P" && grep -qx 'numa_balancing 0' "$P" || stop "host settings in $P"
! env | grep -qE '^(B2_|PG_|RESTATE_|DLW_)' || stop "B2_, PG_, RESTATE_ or DLW_ variables are set"
echo "session ${P%.host.txt}; original $(wc -l < "$R/original.manifest") files; only bench/durability/snc.py changed since $C"
touch "$R/step3.ok" && echo "STEP 3 OK"
```
It must end with `STEP 3 OK`.

## 4. Attempt 1, detached (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" || exit 1; stop() { echo "STOP: $*"; exit 1; }
R=/srv/snc-data/dc1-b2-snc-recover; O=/srv/snc-data/dc1-b2-snc
test -f "$R/step3.ok" || stop "step 3 did not pass"; test ! -e "$R/a1" || stop "$R/a1 exists"
A=$(python3 -c "import json,sys; sys.path.insert(0,'bench'); import b2; print(b2.kill_create_s([json.loads(x) for x in open('$O/runs.jsonl')][:17]))") \
  && [[ "$A" =~ ^-?[0-9]+(\.[0-9]+)?$ ]] || stop "aim: '$A'"
mkdir -p "$R/a1/mnt" || stop "cannot create $R/a1"; echo "aim $A"
env -u B2_TEST DLW_MNT="$R/a1/mnt" setsid nohup bash -c "taskset -c 2,4,6,8,10,12,14,16 python3 bench/b2_recover.py snc $R/a1 31305 $A; echo \"exit \$?\"" > "$R/a1.txt" 2>&1 < /dev/null &
sleep 300; tail -n 3 "$R/a1.txt"
```
Repeat this block every 2 minutes until `a1.txt` ends with an `exit` line:
```bash
date -u; tail -n 3 /srv/snc-data/dc1-b2-snc-recover/a1.txt
```

## 5. Attempt 2, only if attempt 1 is invalid (Claude Code)
Attempt 1 is invalid as the runner judges it if it ended `exit 2`, or its first line starting `{"recovery"` is missing
or has `"recovery": null`. The block applies that rule: if attempt 1 is valid it prints `no attempt 2` and launches
nothing; otherwise it launches attempt 2 only after the decision, the aim and the attempt directory are all checked.
```bash
cd "$(git rev-parse --show-toplevel)" || exit 1; stop() { echo "STOP: $*"; exit 1; }
R=/srv/snc-data/dc1-b2-snc-recover; O=/srv/snc-data/dc1-b2-snc
test -f "$R/step3.ok" || stop "step 3 did not pass"; grep -q '^exit' "$R/a1.txt" || stop "attempt 1 has not ended"
V=$(python3 -c "import json,sys; L=open(sys.argv[1]).read().splitlines(); r=json.loads(next((x for x in L if x.startswith('{\"recovery\"')), '{\"recovery\": null}')); print('invalid' if 'exit 2' in L or not r.get('recovery') else 'valid')" "$R/a1.txt") || stop "retry decision"
if [ "$V" = valid ]; then echo "attempt 1 is valid: no attempt 2"; else
  test "$V" = invalid || stop "retry decision: '$V'"; test ! -e "$R/a2" || stop "$R/a2 exists"
  A=$(python3 -c "import json,sys; sys.path.insert(0,'bench'); import b2; r=[json.loads(x) for x in open('$O/runs.jsonl')][:17]; m=[json.loads(x) for x in open('$R/a1.txt') if x.startswith('{\"recovery\"')]; print(b2.kill_create_s(r + [dict(m[0], kind='recover')] if m else r))") \
    && [[ "$A" =~ ^-?[0-9]+(\.[0-9]+)?$ ]] || stop "aim: '$A'"
  mkdir -p "$R/a2/mnt" || stop "cannot create $R/a2"; echo "attempt 1 invalid; aim $A"
  env -u B2_TEST DLW_MNT="$R/a2/mnt" setsid nohup bash -c "taskset -c 2,4,6,8,10,12,14,16 python3 bench/b2_recover.py snc $R/a2 31305 $A; echo \"exit \$?\"" > "$R/a2.txt" 2>&1 < /dev/null &
  sleep 300; tail -n 3 "$R/a2.txt"
fi
```
If attempt 2 was launched, repeat `date -u; tail -n 3 /srv/snc-data/dc1-b2-snc-recover/a2.txt` every 2 minutes until
it ends with an `exit` line.

## 6. Summary, and the original unchanged (Claude Code)
```bash
set -o pipefail; stop() { echo "STOP: $*"; exit 1; }
R=/srv/snc-data/dc1-b2-snc-recover; O=/srv/snc-data/dc1-b2-snc
for a in a1 a2; do test ! -f "$R/$a.txt" || { echo "== $a"; grep -a '^{\|^exit' "$R/$a.txt"; }; done
test -f "$R/step3.ok" && test -s "$R/original.manifest" || stop "step 3 did not pass"
for a in a1 a2; do test ! -f "$R/$a.txt" || grep -q '^exit' "$R/$a.txt" || stop "attempt $a has not ended"; done
test -f "$R/a2.txt" || python3 -c "import json,sys; L=open(sys.argv[1]).read().splitlines(); r=json.loads(next((x for x in L if x.startswith('{\"recovery\"')), '{\"recovery\": null}')); sys.exit(1 if 'exit 2' in L or not r.get('recovery') else 0)" "$R/a1.txt" \
  || stop "attempt 1 is invalid and attempt 2 was not run: run step 5"
(cd "$O" && sha256sum --quiet -c "$R/original.manifest" \
  && find runs.jsonl report run018-recover-* run019-recover-* -type f | LC_ALL=C sort | cmp -s - <(cut -c 67- "$R/original.manifest")) \
  || stop "ORIGINAL CHANGED: do not publish; report to cody"
touch "$R/step6.ok" && echo "ORIGINAL UNCHANGED"
```
It must end with `ORIGINAL UNCHANGED`. The check covers `runs.jsonl`, `report` and the two original recovery
directories; nothing in this card writes to the rest of `/srv/snc-data/dc1-b2-snc`, and the 19-run record is on
branch `r640-dc1-b2-snc`.

## 7. Make sure nothing runs (Claude Code, a block of its own)
```bash
cd "$(git rev-parse --show-toplevel)"; python3 -c "import subprocess,sys; sys.path.insert(0,'bench'); import b2; [b2.kill_tree(int(p)) for p in subprocess.run(['pgrep','-f','^python3 bench/b2_recover.py'],capture_output=True,text=True).stdout.split()]"; sleep 10
X=$({ pgrep -a -x 'snc_server|net_bench|resp_bench'; pgrep -af '^python3 .*bench/'; })
[ -z "$X" ] && echo "nothing running" || { echo "$X"; echo "STOP: still running"; exit 1; }
```

## 8. Push the evidence (Claude Code)
Nothing under `/srv/snc-data` is changed or deleted here. If this step stops, report the output; it may be run again
as written.
```bash
cd "$(git rev-parse --show-toplevel)" || exit 1; set -o pipefail; stop() { echo "STOP: $*"; git checkout -q main; exit 1; }
R=/srv/snc-data/dc1-b2-snc-recover; B=r640-dc1-b2-snc-recover; OUT=bench/results/dc1-trackb/b2-r640-snc-recover
test -f "$R/step6.ok" || stop "step 6 did not pass: nothing is published"
P=$(ls -d /srv/snc-data/dc1-b2-snc-recover-s2*.host.txt | LC_ALL=C sort | tail -n 1) || stop "no session files"
git fetch origin && git checkout -B "$B" origin/main && mkdir -p "$OUT" || stop "branch"
cp "$R"/a*.txt "$R"/identity.json "$R"/original-identity.json "$R"/scripts.sha256 "$R"/sudo.txt "$R"/original.manifest "$P" "$OUT"/ \
  && cp "${P%.host.txt}.idle.txt" "$OUT/idle-$(basename "${P%.host.txt}").txt" || stop "copy"
for a in a1 a2; do
  test -d "$R/$a" || continue
  for f in server.log load.txt; do test ! -f "$R/$a/$f" || cp "$R/$a/$f" "$OUT/$a.$f" || stop "copy $a/$f"; done
  (cd "$R/$a" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum && { test ! -f acks || wc -l acks; }) > "$OUT/$a.files.sha256" \
    || stop "manifest of $R/$a"
done
git add "$OUT" && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
  commit -q -m "dc1 B2 snc recovery replacement measurement: $(basename "${P%.host.txt}")" || stop "commit"
test -z "$(git status --porcelain --ignored -- "$OUT")" \
  && test "$(git ls-tree -r --name-only HEAD -- "$OUT" | wc -l)" = "$(find "$OUT" -type f | wc -l)" || stop "commit incomplete"
H=$(git rev-parse HEAD)
if O=$(git ls-remote --exit-code origin "refs/heads/$B" | cut -f 1); then
  git fetch -q origin "$O" && test "$(git rev-parse "$O^{tree}")" = "$(git rev-parse HEAD^{tree})" || stop "origin/$B exists with other content"
  H=$O
else
  git push -u origin "$B" || stop "push failed; evidence stays in $R"
fi
test "$(git ls-remote origin "refs/heads/$B" | cut -f 1)" = "$H" || stop "origin/$B is not $H"
echo "PUSHED $B $H"; git checkout -q main; git status --short
```
Report to cody: the step-6 output, the step-7 output, and the `PUSHED` line with its commit. Do not interpret the
numbers. Do not delete anything under `/srv/snc-data`.
