# R640 card AFR-R49-T3: late WAL writes after SIGKILL, main vs the fix, on /srv/snc-data

**Time: about 55 minutes** (45 of them the run itself). Revision 2: no root needed. It resumes from revision 1's
`/srv/snc-data/afr-r49-t3/` (worktrees and builds of main `bf92cac2` and the fix `b03abd71`), which stopped at
`sudo` in step 3 with nothing run.

For Claude Code on the R640, in the lab's checkout of codypendant/SNC-server-OS, detached at the commit cody's paste
names. Run exactly these steps, in order, and nothing else. Bash timeout 600000 ms for every block; step 3 runs
detached and is polled. If a step says stop, stop and report.

**Why.** AFR-R-49 (`docs/AFR_R49_FIX_DESIGN.md`): a SIGKILLed process's in-flight io_uring WAL write can land after
the reap, so a restart reads a segment the dead process is still writing ("WAL gap"). The fix makes writers flock
their files and a start wait for those locks. Design section 9 makes this run on the R640's data disk and kernel the
merge condition. Hosted runners (45 min per job, 3 jobs per arm under dd load) came up on two kernels:
on 7.0.0-1018-aws main had 10 WAL gaps in 471 runs and the fix 0 in 244; on 7.0.0-1020-azure main 0 in 291, the
fix 0 in 462.

**What runs.** `experiments/wal_gap_late_write/t3_loop.sh`, as user solo: `test_crash` (SIGKILL mid-write, restart,
check every acknowledged write) in a loop, three loops for main and three for the fix, side by side, for 45 minutes,
with a `dd oflag=direct` loop as disk load. `test_crash` makes its data directory at a path compiled in
(`/tmp/snc-crash-XXXXXX`); step 2 changes that one string in both worktrees' copy of `tests/test_crash.cpp` to
`/srv/snc-data/afr-r49-t3/data/snc-crash-XXXXXX` and rebuilds `test_crash`, so every data directory is on the data
disk. The engine code is untouched.

**Writes.** Only `/srv/snc-data/afr-r49-t3/`; step 5 deletes it after copying the results. Results go to branch
`r640-afr-r49-t3`.

## 1. Identity (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; git rev-parse HEAD; git status --short | head
T=/srv/snc-data/afr-r49-t3; FIX=b03abd712cf98572651d691db1b4969cc9b62831
git diff --quiet "$FIX" HEAD -- src include tests CMakeLists.txt && echo "CODE SAME AS FIX"
uname -r; findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data
git -C "$T/src-main" rev-parse HEAD; git -C "$T/src-fix" rev-parse HEAD; ls "$T"
```
Stop if `git status` lists anything, `CODE SAME AS FIX` is missing, `/srv/snc-data` is not ext4 on the data SSD,
less than 20 GB is free, or the two worktrees are not at `bf92cac21e295c6179abcaf3bd52749760889457` and `$FIX`.

## 2. Point test_crash at the data disk and rebuild it (Claude Code)
```bash
T=/srv/snc-data/afr-r49-t3; mkdir -p "$T/data"; rm -f "$T/sudo.txt" "$T/run.log"
for r in main fix; do
  sed -i 's|"/tmp/snc-crash-XXXXXX"|"/srv/snc-data/afr-r49-t3/data/snc-crash-XXXXXX"|' "$T/src-$r/tests/test_crash.cpp"
  git -C "$T/src-$r" diff --stat; grep -c '/srv/snc-data/afr-r49-t3/data/snc-crash-XXXXXX' "$T/src-$r/tests/test_crash.cpp"
  cmake --build "$T/build-$r" -j 16 --target test_crash > /dev/null && echo "BUILD OK $r"
done
```
Stop unless each worktree shows exactly `tests/test_crash.cpp | 2 +-`, the count `1`, and `BUILD OK`.

## 3. Run, detached (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; T=/srv/snc-data/afr-r49-t3
setsid nohup experiments/wal_gap_late_write/t3_loop.sh "$T/build-main" "$T/build-fix" "$T/run" 45 \
  > "$T/run.log" 2>&1 < /dev/null & sleep 20; cat "$T/run.log"; ls "$T/run"; ls "$T/data" | head -3
```
Expect the kernel and the `/srv/snc-data` mount line, `*.run.log` files in `run/`, and `snc-crash-*` directories
appearing in `data/` (they come and go). Then every 10 minutes:
```bash
T=/srv/snc-data/afr-r49-t3; ls "$T/run" | grep -c fail- ; grep -c RESULT "$T/run.log"
```
until `RESULT` appears 6 times (about 46 minutes).

## 4. Read the result (Claude Code)
```bash
T=/srv/snc-data/afr-r49-t3; grep RESULT "$T/run.log"
for f in "$T"/run/*.fail-*.log; do [ -e "$f" ] && { echo "== $f"; grep -m3 -E "WAL gap|still locked|CHECK failed|storage" "$f"; }; done
```
PASS: the three `fix-*` lines have `failed=0`. The `main-*` lines are the control: report their `wal_gap` total. If
main has `wal_gap=0` everywhere, the run did not reproduce the defect here, and the result is INCONCLUSIVE, not PASS.
Any `fix` failure, of any kind, is FAIL: report its first lines.

## 5. Push the results and clean up (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; T=/srv/snc-data/afr-r49-t3; R=bench/results/r640-afr-r49-t3; mkdir -p "$R"
cp "$T/run.log" "$T/run/host.txt" "$T"/run/*.result "$R"/; cp "$T"/run/*.fail-*.log "$R"/ 2>/dev/null
git -C "$T/src-main" diff > "$R/test_crash.patch"; git rev-parse HEAD > "$R/commit.txt"
git checkout -b r640-afr-r49-t3 && git add "$R" && git commit -q -m "R640 AFR-R49-T3: test_crash under dd load, main vs fix" \
  && git push -u origin r640-afr-r49-t3 && echo "PUSHED"
git worktree remove --force "$T/src-main"; git worktree remove --force "$T/src-fix"; rm -rf "$T"
[ -e "$T" ] && echo "CLEANUP FAILED"; git checkout main
```
Report `PUSHED`, the six `RESULT` lines and PASS / FAIL / INCONCLUSIVE.

## Outcome (2026-12-18)
Run at 8b3ff361 on kernel 6.8.0-155 (branch `r640-afr-r49-t3`, 010ad015): fix 0 failures in 1,638 runs, main 0 WAL
gaps in 1,655: INCONCLUSIVE. The late-write probe (T3b, branch `r640-afr-r49-t3b`, 90672747) on the same disk and
load: 10 of 200 trials changed after the reap without the flock barrier, 0 of 200 with it. cody accepted T3 plus
T3b as the R640 condition (card tap, 2026-12-18 12:43:06 UTC); #431 merged.
