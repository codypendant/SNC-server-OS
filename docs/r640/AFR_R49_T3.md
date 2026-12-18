# R640 card AFR-R49-T3: late WAL writes after SIGKILL, main vs the fix, on /srv/snc-data

**Time: about 60 minutes** (45 of them the run itself).

For Claude Code on the R640, in the lab's checkout of codypendant/SNC-server-OS. cody's paste names the fix commit
(`FIX=`); the checkout is detached at that commit when this card starts. Run exactly these steps, in order, and nothing
else. Bash timeout 600000 ms for every block; step 3 runs detached and is polled. If a step says stop, stop and report.

**Why.** AFR-R-49 (`docs/AFR_R49_FIX_DESIGN.md`): a SIGKILLed process's in-flight io_uring WAL write can land after
the reap, so a restart reads a segment the dead process is still writing ("WAL gap"). The fix makes writers flock
their files and a start wait for those locks. Section 9 of the design makes this run on the R640's data disk and
kernel the merge condition. Hosted runner (kernel 7.0.0-1020-azure, 45 min, 3 loops per arm under dd load): main
10 WAL gaps in 762 runs, the fix 0 in 706.

**What runs.** `experiments/wal_gap_late_write/t3_loop.sh`: `test_crash` (SIGKILL mid-write, restart, check every
acknowledged write) in a loop, three loops for main `bf92cac2` and three for the fix, side by side, for 45 minutes,
with a `dd oflag=direct` loop as disk load. Every data directory is on `/srv/snc-data` (each loop's `/tmp` is a bind
mount there, in its own mount namespace, so nothing else on the host sees it).

**Root.** Step 3 uses `sudo -n` (cody's decision of 2026-12-06, `docs/r640/README.md`, Root) for the mount namespace;
the evidence records `sudo -n -l`.

**Writes.** `/srv/snc-data/afr-r49-t3/` (two source worktrees, builds, the run; a few GB at most). Step 5 deletes it
after copying the results. Nothing else under `/srv/snc-data` is touched. Results go to branch `r640-afr-r49-t3`.

## 1. Identity (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; git rev-parse HEAD; git status --short | head
uname -r; findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data; nproc
[ -e /srv/snc-data/afr-r49-t3 ] && echo "EXISTS: earlier run"
```
Stop if `HEAD` is not the paste's `FIX`, `git status` lists anything, `/srv/snc-data` is not ext4 on the data SSD, less
than 20 GB is free, or `EXISTS` is printed.

## 2. Build both (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; FIX=$(git rev-parse HEAD); MAIN=bf92cac21e295c6179abcaf3bd52749760889457
O=$HOME/openssl-3.5.10; [ -x "$O/bin/openssl" ] || tools/build_openssl.sh "$O" > /tmp/afr-r49-openssl.log 2>&1
T=/srv/snc-data/afr-r49-t3; mkdir "$T"
for r in main fix; do
  [ $r = main ] && S=$MAIN || S=$FIX
  git worktree add --detach "$T/src-$r" "$S" > /dev/null 2>&1 \
    && cmake -S "$T/src-$r" -B "$T/build-$r" -DCMAKE_BUILD_TYPE=RelWithDebInfo -DOPENSSL_ROOT_DIR="$O" > /dev/null \
    && cmake --build "$T/build-$r" -j 16 --target test_crash > /dev/null && echo "BUILD OK $r $(git -C "$T/src-$r" rev-parse HEAD)"
done
```
Stop unless both `BUILD OK main bf92cac2…` and `BUILD OK fix <FIX>` are printed.

## 3. Run, detached (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; T=/srv/snc-data/afr-r49-t3
sudo -n -l > "$T/sudo.txt" 2>&1
sudo -n setsid nohup experiments/wal_gap_late_write/t3_loop.sh "$T/build-main" "$T/build-fix" "$T/run" 45 \
  > "$T/run.log" 2>&1 < /dev/null & sleep 5; cat "$T/run.log"
```
Expect the kernel and the `/srv/snc-data` mount line. Then every 10 minutes:
```bash
T=/srv/snc-data/afr-r49-t3; tail -3 "$T/run.log"; ls "$T/run/out" | grep -c fail- ; grep -c RESULT "$T/run.log"
```
until `RESULT` appears 6 times (about 46 minutes).

## 4. Read the result (Claude Code)
```bash
T=/srv/snc-data/afr-r49-t3; grep RESULT "$T/run.log"
for f in "$T"/run/out/*.fail-*.log; do [ -e "$f" ] && { echo "== $f"; grep -m3 -E "WAL gap|still locked|CHECK failed|storage" "$f"; }; done
```
PASS: the three `fix-*` lines have `failed=0`. The `main-*` lines are the control: report their `wal_gap` total. If
main has `wal_gap=0` everywhere, the run did not reproduce the defect here, and the result is INCONCLUSIVE, not PASS.
Any `fix` failure, of any kind, is FAIL: report its first lines.

## 5. Push the results and clean up (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; T=/srv/snc-data/afr-r49-t3; R=bench/results/r640-afr-r49-t3; mkdir -p "$R"
sudo -n chown -R "$(id -u):$(id -g)" "$T/run"
cp "$T/run.log" "$T/sudo.txt" "$T/run/out/host.txt" "$T"/run/out/*.result "$R"/; cp "$T"/run/out/*.fail-*.log "$R"/ 2>/dev/null
git rev-parse HEAD > "$R/commit.txt"
git checkout -b r640-afr-r49-t3 && git add "$R" && git commit -q -m "R640 AFR-R49-T3: test_crash under dd load, main vs fix" \
  && git push -u origin r640-afr-r49-t3 && echo "PUSHED"
git worktree remove --force "$T/src-main"; git worktree remove --force "$T/src-fix"; sudo -n rm -rf "$T"
[ -e "$T" ] && echo "CLEANUP FAILED"; git checkout main
```
Report `PUSHED`, the six `RESULT` lines and PASS / FAIL / INCONCLUSIVE.
