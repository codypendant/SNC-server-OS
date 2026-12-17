# R640 card S3-TLS: TLS cost on the client port, with and without a handshake flood

**RAN ONCE at `b07fe21`, 2026-12-17 01:49-01:57 UTC: INCOMPLETE** (branch `r640-s3-tls-cost`, 0b3241c): floods not
matched between modes, caused by the flood generator (TIME_WAIT on its own ports against the plain server). Never
cited as a pass. Do not run this card again; the second run is `TB_S3_TLS_COST_2.md`.

**Time: about 25 minutes**: OpenSSL build about 5, SNC build about 5, the runs about 10 (7 reps of 4 modes, 10 s each).

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS, with the approved commit
checked out by cody's paste line, which names its full SHA. Run exactly these steps,
in order, and nothing else. Run every block with the Bash timeout set to 600000 ms. Do not change any flag, CPU or
limit, and do not rerun a step that reported a result. If a step says stop, stop and report the output.

**Authorization.** cody said yes on 2026-12-17 00:42 UTC to this run, the R640 run of PR #357's flood-cost question
(port authentication S3, `docs/PORT_AUTHENTICATION_DESIGN.md` sections 9, 13 and 19). This card runs only when cody
hands it over.

**Why.** On the 4-vCPU dev VM, TLS met the section 9 limits without a flood but not under a ClientHello flood (0.68x
throughput, 4.1x p99 against plain under the same flood), and that VM cannot tell TLS cost from a CPU shortage: the
flood generator, the handshake thread and the client shared 4 CPUs. Here every party has its own core.

**Frozen before results (method and limits).**
- Code: the full SHA in cody's paste line (PR #357 head; step 1 checks HEAD equals it and the tree is clean),
  RelWithDebInfo built fresh into `build-s3/`, OpenSSL 3.5.10 built by `tools/build_openssl.sh` into
  `$HOME/openssl-3.5.10` and linked statically (step 3 and the runner check both binaries).
- Runner: `bench/tls_cost.py --reps 7 --seconds 10 --flood --server-cpus 2,4 --server-mask 2,4,10,12 --bench-cpu 6
  --data-root /srv/snc-data/s3-tls-cost`, itself under `taskset -c 8`. All CPUs on NUMA node 0 (even CPUs), with the
  data SSD and NIC. One snc_server per rep and mode, 2 shards pinned to CPUs 2 and 4, its other threads (the TLS
  handshake thread among them) on 10 and 12; net_bench closed loop, 1 thread on CPU 6, depth 12, durable deposits,
  100,000 objects; the flood (silent TCP and ClientHellos from 127.0.0.2-9, two threads) from the runner on CPU 8.
  Modes in each rep, in order: plain, TLS, plain+flood, TLS+flood. The flood starts once the server listens, before
  net_bench starts, and stops after net_bench exits; net_bench logs its measured window (monotonic clock), and the
  runner logs the flood's start and end on the same clock, with connects, ClientHellos sent and errors.
- Gates (section 9, unchanged), on the medians of the 7 reps: **G1** TLS vs plain and **G2** TLS+flood vs
  plain+flood (M4), each PASS when throughput is at least 0.90x and p99 at most 1.10x, else FAIL. The runner prints
  `VERDICT` and writes it to `tls_cost.json`, with each mode's min, max and coefficient of variation, and every
  0.5 s sample of each server and net_bench thread (TID, name, allowed CPUs, current CPU, CPU ticks).
- The server's other threads (main, admin, the certificate-expiry thread, which starts before the shards pin and
  sleeps 24 h) may run on any CPU of the mask; their CPU ticks are in the samples.
- **INCOMPLETE, never PASS or FAIL**, when the runner cannot show the conditions: HEAD or tree not as above, the
  output directory not empty, a binary linking libssl dynamically or not OpenSSL 3.5.10, the CPUs in use not distinct
  cores (`lscpu -e`, no SMT siblings) of one NUMA node, any sample in a measured window with a shard thread off its
  CPU, the handshake thread (`snc-tls`, by TID) allowed or running outside 10 and 12, a net_bench thread off its CPUs,
  fewer than 3 samples in a window, any sample in a window without the server's, net_bench's and the runner's
  threads, a runner thread off CPU 8, a flood worker dead, failed or without new connects and ClientHellos in any
  sample interval of the window, a rep that errs or times out (net_bench is killed and reaped first), or the two
  flood modes' median in-window ClientHellos sent whole per second, or connections established per second (counted
  at close), more than 25% apart or under 1000/s. The runner raises its open-file limit (`RLIMIT_NOFILE`) to the
  hard limit, at most 65,536, before any rep, since the flood holds about 1,700 sockets; below 4,096 it is
  INCOMPLETE before any rep. The runner then exits 3 and lists the reasons.
- Scope: the flood comes from 8 addresses, so with at most 4 handshakes per address it holds at most 32 of the 64
  stranger slots: the flood does not exhaust the pool, and G2 measures cost, not admission. A flood from 64 or more addresses fills it and locks out
  new clients (Duet, PR #357 round 1); that limit is recorded in design section 19 and not measured here.
- One run counts. A runner error, a stop before `VERDICT` or an `INCOMPLETE` verdict is `INCOMPLETE`; nothing is
  rerun without a new card.

**Root.** Under cody's decision of 2026-12-06 (`docs/r640/README.md`, Root), step 2 is run by Claude Code itself
with `sudo -n`, and its evidence records `sudo -n -l` and `ls -l bench/root_prep.sh`.

**Writes.** `$HOME/openssl-3.5.10` (if missing), `build-s3/` in the checkout, `/srv/snc-data/s3-tls-cost` (one
server data directory at a time, each removed after its rep) and files next to it, and the results directory in the
repo, pushed to branch `r640-s3-tls-cost`. Nothing else under `/srv/snc-data` is touched.

**Safe to stop** at any point: each finished rep is a line in `/srv/snc-data/s3-tls-cost.run.log`; run step 5 to push
what exists, marked `INCOMPLETE`.

## 1. Check the commit, nothing running, room and build tools (Claude Code)
```bash
APPROVED=<the full SHA from cody's paste line>
cd "$(git rev-parse --show-toplevel)" && git status --short && git log --oneline -1 \
  && test "$(git rev-parse HEAD)" = "$APPROVED" && echo "commit ok"
git remote get-url origin; findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data
for p in /srv/snc-data/s3-tls-cost /srv/snc-data/s3-tls-cost.out /srv/snc-data/s3-tls-cost.run.log bench/results/r640-s3-tls-cost; do test -e "$p" && echo "EARLIER RUN EXISTS: $p"; done
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|postgres|fio|blktrace'; pgrep -af '^python3 bench/'; } || echo "nothing running"
command -v perl make gcc g++ cmake python3 git > /dev/null && echo "tools ok"; echo "nofile $(ulimit -Sn) $(ulimit -Hn)"; nproc; lscpu | grep -E '^NUMA node[01] CPU'
```
Stop and report if `git status` lists any change, `commit ok` is missing, the remote is not
codypendant/SNC-server-OS, `/srv/snc-data` is not a mounted device, less than 20 GB is free there, `EARLIER RUN
EXISTS` is printed, anything is running, `tools ok` is missing, the second `nofile` number (hard limit) is below 4096, or NUMA node 0 is not the even CPUs.

## 2. Root: host settings and idle baseline (Claude Code, `sudo -n`)
`bench/root_prep.sh` sets the governor and `numa_balancing` (they reset at every reboot), checks the data device is
the Samsung `ARFX3840` SSD and records a 10 s idle baseline. No sampler.
```bash
cd "$(git rev-parse --show-toplevel)"; { sudo -n -l; ls -l bench/root_prep.sh; } > /srv/snc-data/s3-tls-cost.sudo.txt 2>&1; cat /srv/snc-data/s3-tls-cost.sudo.txt
sudo -n bench/root_prep.sh /srv/snc-data/s3-tls-cost
```
It must end with `ROOT STEP OK`, with the governor line `72 performance` and `numa_balancing 0` above it. Stop and
report otherwise.

## 3. Build OpenSSL 3.5.10 and SNC (Claude Code)
`tools/build_openssl.sh` checks upstream for a newer 3.5 release and for advisories, and fails closed.
```bash
cd "$(git rev-parse --show-toplevel)"; O=$HOME/openssl-3.5.10
tools/build_openssl.sh "$O" > /srv/snc-data/s3-tls-cost.openssl.log 2>&1 || echo "OPENSSL BUILD FAILED"
"$O/bin/openssl" version
rm -rf build-s3; cmake -S . -B build-s3 -DCMAKE_BUILD_TYPE=RelWithDebInfo -DOPENSSL_ROOT_DIR="$O" > /dev/null \
  && cmake --build build-s3 -j 16 --target snc_server net_bench > /dev/null && echo "BUILD OK"
for b in snc_server net_bench; do ldd build-s3/$b | grep -E 'libssl|libcrypto' && echo "DYNAMIC OPENSSL: $b"; done
build-s3/snc_server --versions; git status --short
git rev-parse HEAD > /srv/snc-data/s3-tls-cost.commit.txt; cat /srv/snc-data/s3-tls-cost.commit.txt
```
Stop and report if `OPENSSL BUILD FAILED` is printed, `openssl version` does not print `OpenSSL 3.5.10`, or `BUILD OK`
is missing, `DYNAMIC OPENSSL` is printed, `--versions` does not start with `OpenSSL 3.5.10`, or `git status` lists
anything (and show the last 30 lines of `/srv/snc-data/s3-tls-cost.openssl.log` if OpenSSL failed).

## 4. Run (Claude Code)
```bash
APPROVED=<the full SHA from cody's paste line>
cd "$(git rev-parse --show-toplevel)"; mkdir /srv/snc-data/s3-tls-cost
OPENSSL35=$HOME/openssl-3.5.10/bin/openssl taskset -c 8 python3 bench/tls_cost.py build-s3 /srv/snc-data/s3-tls-cost.out \
  --approved "$APPROVED" --reps 7 --seconds 10 --flood --server-cpus 2,4 --server-mask 2,4,10,12 --bench-cpu 6 \
  --data-root /srv/snc-data/s3-tls-cost > /srv/snc-data/s3-tls-cost.run.log 2>&1; echo "runner exit $?"
grep -c '"rep"' /srv/snc-data/s3-tls-cost.run.log; grep VERDICT /srv/snc-data/s3-tls-cost.run.log || echo "INCOMPLETE"
```
Expect `runner exit 0`, 28 rep lines and a `VERDICT` line. `runner exit 3` means INCOMPLETE: the reasons follow the
`INCOMPLETE:` line. Go on to step 5 either way.

## 5. Push the results (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; R=bench/results/r640-s3-tls-cost; mkdir -p "$R"
for f in run.log host.txt idle.txt sudo.txt commit.txt; do
  cp "/srv/snc-data/s3-tls-cost.$f" "$R"/ || echo "INCOMPLETE: no s3-tls-cost.$f" | tee -a "$R/INCOMPLETE"; done
cp -r /srv/snc-data/s3-tls-cost.out/logs "$R"/ 2>/dev/null
cp /srv/snc-data/s3-tls-cost.out/tls_cost.json "$R"/ 2>/dev/null || echo "INCOMPLETE: no tls_cost.json" | tee "$R/INCOMPLETE"
grep -q '^VERDICT {"tls": "[PF]' "$R/s3-tls-cost.run.log" \
  || { echo "INCOMPLETE: no PASS/FAIL verdict"; grep -A40 '^INCOMPLETE' "$R/s3-tls-cost.run.log"; } | tee -a "$R/INCOMPLETE"
tail -n 40 /srv/snc-data/s3-tls-cost.openssl.log > "$R/openssl.tail.txt"; lscpu > "$R/lscpu.txt"
git checkout -b r640-s3-tls-cost && git add "$R" && git commit -q -m "R640 S3-TLS: TLS cost on the client port, with and without a handshake flood" \
  && git push -u origin r640-s3-tls-cost && echo "PUSHED"
grep VERDICT "$R/s3-tls-cost.run.log"; cat "$R/INCOMPLETE" 2>/dev/null
```
Report `PUSHED`, the `VERDICT` line and any `INCOMPLETE` reasons. Then `git checkout main` so the next card starts from main. Leave
`/srv/snc-data/s3-tls-cost*` and `build-s3/` in place.
