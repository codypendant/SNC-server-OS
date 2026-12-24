# R640 card D02-K2-COST: what does the K2 watermark cost? (AFR-D-02 D02-3, gate 3)

**DRAFT for Codex and Duet. Not authorized: it runs only when cody says go and hands over the paste line.**

**Time: about 20 minutes**: two builds about 10, the runs about 8 (7 reps x 2 depths x 2 arms, 10 s each).

For Claude Code on the R640, inside the lab's checkout of codypendant/SNC-server-OS. Run exactly these steps, in
order, and nothing else. Bash timeout 600000 ms for every block. Do not change any flag, CPU or limit, and do not
rerun a step that reported a result. If a step says stop, stop and report the output.

**Question.** The K2 watermark (docs/AFR_D02_K2_GATE2.md) adds one synced 4 KiB write per WAL flush, and every
acknowledgement waits for it. D02-3 admits a single-copy candidate only if it stays within 10% throughput and 10%
p99 of the engine without it, with no flag (docs/AFR_D02_END_OF_LOG_DESIGN.md section 9, D02-3).

**Frozen before results.**
- Code: two full SHAs in cody's paste line: `MAIN` (the base the K2 branch starts from) and `K2` (the K2 branch
  head). Each is built fresh, RelWithDebInfo, `snc_server net_bench snc_witness snc_ctl`.
- Runner: `bench/k2_cost.py` from the `K2` checkout, under `taskset -c 8`:
  `--reps 7 --seconds 10 --server-cpus 2,4 --server-mask 2,4,10,12 --bench-cpu 6 --data-root /srv/snc-data/d02-k2-cost`.
  All CPUs on NUMA node 0 with the data SSD. Each run: a lone lease authority, a fresh `snc_server` (2 shards,
  durable WAL, defaults otherwise) on its own directory under `/srv/snc-data/d02-k2-cost`, then `net_bench` closed
  loop, 1 thread, 100,000 objects, durable deposits only (`--reads 0`), at depth 1 and at depth 12. Arms alternate
  order every rep.
- Gate, per depth, on the medians of 7 reps: **PASS** when K2's throughput is at least 0.90x MAIN's and K2's p99
  at most 1.10x MAIN's. VERDICT PASS only if both depths pass; otherwise FAIL.
- **INCOMPLETE**, never PASS or FAIL: a run errs or times out, the output directory is not empty, a K2 data
  directory has no `wal/s000/watermark` or a MAIN one has one, or an arm has fewer than 7 reps at a depth. The
  runner then exits 3 and lists the reasons. One run counts; nothing is rerun without a new card.

**Root.** Step 2 runs `bench/root_prep.sh` with `sudo -n` (cody's decision of 2026-12-06, `docs/r640/README.md`).

**Writes.** `/srv/snc-data/d02-k2-cost*` only (none may exist before step 1; the builds and MAIN's worktree go
in `/srv/snc-data/d02-k2-cost.build`, made fresh in step 3), and the results directory, pushed to branch
`r640-d02-k2-cost`. Nothing that existed before the run is removed.

## 1. Commits, nothing running, room (Claude Code)
```bash
MAIN=<full SHA from cody's paste line>; K2=<full SHA from cody's paste line>
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch -q origin && git checkout -q "$K2" \
  && test "$(git rev-parse HEAD)" = "$K2" && git merge-base --is-ancestor "$MAIN" "$K2" && echo "commits ok"
findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data; uname -r
ls -d /srv/snc-data/d02-k2-cost* 2>/dev/null | sed 's/^/EARLIER RUN EXISTS: /'; git worktree list
{ pgrep -a -x 'snc_server|net_bench|snc_witness|fio'; pgrep -af '^python3 bench/'; } || echo "nothing running"
lscpu | grep -E '^NUMA node[01] CPU'
```
Stop if `git status` lists anything, `commits ok` is missing, `git worktree list` names a path under
`/srv/snc-data/d02-k2-cost`, `/srv/snc-data` is not ext4 on the Samsung SSD,
less than 20 GB is free, `EARLIER RUN EXISTS` is printed, anything is running, or NUMA node 0 is not the even CPUs.

## 2. Root: host settings (Claude Code, `sudo -n`)
```bash
cd "$(git rev-parse --show-toplevel)"; { sudo -n -l; ls -l bench/root_prep.sh; } > /srv/snc-data/d02-k2-cost.sudo.txt 2>&1
sudo -n bench/root_prep.sh /srv/snc-data/d02-k2-cost
```
It must end with `ROOT STEP OK`, with `72 performance` and `numa_balancing 0` above it. Stop otherwise.

## 3. Build both arms (Claude Code)
```bash
MAIN=<full SHA>; K2=<full SHA>; cd "$(git rev-parse --show-toplevel)"; O=$HOME/openssl-3.5.10
W=/srv/snc-data/d02-k2-cost.build; mkdir "$W" || { echo "STOP: $W exists or unavailable"; exit 1; }
git worktree add --detach "$W/main-src" "$MAIN" > /dev/null || { echo "STOP: worktree"; exit 1; }
for arm in main:$W/main-src k2:.; do b=$W/${arm%%:*}; s=${arm#*:}
  cmake -S "$s" -B "$b" -DCMAKE_BUILD_TYPE=RelWithDebInfo -DOPENSSL_ROOT_DIR="$O" > /dev/null \
    && cmake --build "$b" -j 16 --target snc_server net_bench snc_witness snc_ctl > /dev/null && echo "BUILD OK $b"; done
git -C "$W/main-src" rev-parse HEAD; git rev-parse HEAD; git status --short
```
Stop if a `STOP:` line is printed, either `BUILD OK` is missing, the two SHAs printed are not `MAIN` and `K2`,
or `git status` lists anything. Do not remove or reuse anything on a stop; report it.

## 4. Run (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; mkdir /srv/snc-data/d02-k2-cost
W=/srv/snc-data/d02-k2-cost.build
taskset -c 8 python3 bench/k2_cost.py "$W/main" "$W/k2" /srv/snc-data/d02-k2-cost.out --reps 7 --seconds 10 \
  --server-cpus 2,4 --server-mask 2,4,10,12 --bench-cpu 6 --data-root /srv/snc-data/d02-k2-cost \
  > /srv/snc-data/d02-k2-cost.run.log 2>&1; echo "runner exit $?"
grep -c '"rep"' /srv/snc-data/d02-k2-cost.run.log; grep VERDICT /srv/snc-data/d02-k2-cost.run.log
```
Expect `runner exit 0`, 28 rep lines and a `VERDICT` line. `runner exit 3` is INCOMPLETE. Go on to step 5 either way.

## 5. Push the results (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; R=bench/results/r640-d02-k2-cost; mkdir -p "$R"
for f in run.log sudo.txt host.txt idle.txt; do cp "/srv/snc-data/d02-k2-cost.$f" "$R"/ || echo "missing d02-k2-cost.$f"; done
cp -r /srv/snc-data/d02-k2-cost.out/. "$R"/ 2>/dev/null; uname -r > "$R/kernel.txt"; lscpu > "$R/lscpu.txt"
git checkout -b r640-d02-k2-cost && git add "$R" && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
  commit -q -m "R640 D02-K2-COST: K2 watermark cost (gate 3)" \
  && git push -u origin r640-d02-k2-cost && echo "PUSHED"
grep VERDICT "$R/d02-k2-cost.run.log"
```
Report `PUSHED` and the `VERDICT` line (and the `INCOMPLETE:` lines if any). If `PUSHED` is missing, leave
everything in place and report the error. Then `git checkout main`. Leave `/srv/snc-data/d02-k2-cost*`, including the
builds and MAIN's worktree, in place.
