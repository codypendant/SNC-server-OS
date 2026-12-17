# R640 card S3-TLS-2: TLS cost on the client port, with and without a handshake flood (second run)

**RAN ONCE at `75f2ef7`, 2026-12-17, ending 02:59 UTC: G1 PASS, G2 PASS** (branch `r640-s3-tls-cost-2`, fb92b74;
design section 19). Do not run this card again.

**Time: about 25 minutes**: OpenSSL build about 5, SNC build about 5, the runs about 10 (7 reps of 4 modes, 10 s each).

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS, with the approved commit
checked out by cody's paste line, which names its full SHA. Run exactly these steps,
in order, and nothing else. Run every block with the Bash timeout set to 600000 ms. Do not change any flag, CPU or
limit, and do not rerun a step that reported a result. If a step says stop, stop and report the output.

**Authorization.** A second R640 run needs cody's own yes; this card runs only when cody hands it over. It answers
the same question as card S3-TLS (`TB_S3_TLS_COST.md`): PR #357's flood cost (port authentication S3,
`docs/PORT_AUTHENTICATION_DESIGN.md` sections 9, 13 and 19).

**Why a second run.** Card S3-TLS ran once at `b07fe21` (results on branch `r640-s3-tls-cost`, 0b3241c) and is
INCOMPLETE: the flood was not the same in both modes (median in-window ClientHellos/s 2,635 plain+flood against 5,861
TLS+flood). Cause, reproduced on the dev VM: the old flood closed its sockets with FIN, so against the plain server,
which accepts every connection, each closed socket sat in TIME_WAIT on the flood's own source ports. Once about half
of those ports (bind's half of 8 x 28,232) were taken, `bind()` went from about 10 us to about 3 ms and the flood fell
to about 600/s; the TLS rep right after inherited the TIME_WAITs (dev VM 671/s; R640 TLS rep 0: 674/s). Against TLS
the server closes first, so the flood kept its ports. That run's numbers are never a verdict.

**What changed.** Only the flood generator (`bench/tls_cost.py`, `flood`): it closes with a reset (`SO_LINGER` 0),
so no TIME_WAIT is left on its ports, and it runs on a fixed schedule (open loop) of `--flood-rate` 11,600
connections/s in all, half of them sending a ClientHello, whatever the server does. 11,600/s is the in-window rate
the TLS side received in card S3-TLS reps 1-6 (11,600-11,774 connects/s, 5,800-5,887 ClientHellos/s), so the flood
is no weaker than the one already measured; on the dev VM the new generator held it in both modes for 40 s each
(11,584-11,632/s, TIME_WAIT steady under 800). Gates, reps, modes, CPUs and every other check are unchanged.

**Frozen before results (method and limits).**
- Code: the full SHA in cody's paste line (PR #357 head; step 1 checks HEAD equals it and the tree is clean),
  RelWithDebInfo built fresh into `build-s3/`, OpenSSL 3.5.10 built by `tools/build_openssl.sh` into
  `$HOME/openssl-3.5.10` and linked statically (step 3 and the runner check both binaries).
- Runner: `bench/tls_cost.py --reps 7 --seconds 10 --flood --server-cpus 2,4 --server-mask 2,4,10,12 --bench-cpu 6
  --data-root /srv/snc-data/s3-tls-cost2 --flood-rate 11600`, itself under `taskset -c 8`. All CPUs on NUMA node 0 (even CPUs), with the
  data SSD and NIC. One snc_server per rep and mode, 2 shards pinned to CPUs 2 and 4, its other threads (the TLS
  handshake thread among them) on 10 and 12; net_bench closed loop, 1 thread on CPU 6, depth 12, durable deposits,
  100,000 objects; the flood (silent TCP and ClientHellos from 127.0.0.2-9, two threads, 11,600 connections/s in
  all on a fixed schedule, closed with a reset) from the runner on CPU 8.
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
  sample interval of the window, a flood rep whose in-window connects/s or whole ClientHellos/s fall under 95% of the
  schedule (11,020 and 5,510), a rep that errs or times out (net_bench is killed and reaped first), or the two flood
  modes' median in-window connects/s or ClientHellos/s more than 25% apart or under 1000/s. Connections established
  (counted at close) are recorded, not gated: how many the server lets complete is its answer to the flood. The runner raises its open-file limit (`RLIMIT_NOFILE`) to the
  hard limit, at most 65,536, before any rep, since the flood holds about 1,700 sockets; below 4,096 it is
  INCOMPLETE before any rep. The runner then exits 3 and lists the reasons.
- Scope: the flood comes from 8 addresses, so with at most 4 handshakes per address it holds at most 32 of the 64
  stranger slots: the flood does not exhaust the pool, and G2 measures cost, not admission. A flood from 64 or more addresses fills it and locks out
  new clients (Duet, PR #357 round 1); that limit is recorded in design section 19 and not measured here.
- One run counts. A runner error, a stop before `VERDICT` or an `INCOMPLETE` verdict is `INCOMPLETE`; nothing is
  rerun without a new card.

**Root.** Under cody's decision of 2026-12-06 (`docs/r640/README.md`, Root), step 2 is run by Claude Code itself
with `sudo -n`, and its evidence records `sudo -n -l` and `ls -l bench/root_prep.sh`.

**Writes.** `$HOME/openssl-3.5.10` (if missing), `build-s3/` in the checkout, `/srv/snc-data/s3-tls-cost2` (one
server data directory at a time, each removed after its rep) and files next to it, and the results directory in the
repo, pushed to branch `r640-s3-tls-cost-2`. Nothing else under `/srv/snc-data` is touched.

**Safe to stop** at any point: each finished rep is a line in `/srv/snc-data/s3-tls-cost2.run.log`; run step 5 to push
what exists, marked `INCOMPLETE`.

## 1. Check the commit, nothing running, room and build tools (Claude Code)
```bash
APPROVED=<the full SHA from cody's paste line>
cd "$(git rev-parse --show-toplevel)" && git status --short && git log --oneline -1 \
  && test "$(git rev-parse HEAD)" = "$APPROVED" && echo "commit ok"
git remote get-url origin; findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data
for p in /srv/snc-data/s3-tls-cost2 /srv/snc-data/s3-tls-cost2.out /srv/snc-data/s3-tls-cost2.run.log bench/results/r640-s3-tls-cost-2; do test -e "$p" && echo "EARLIER RUN EXISTS: $p"; done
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
cd "$(git rev-parse --show-toplevel)"; { sudo -n -l; ls -l bench/root_prep.sh; } > /srv/snc-data/s3-tls-cost2.sudo.txt 2>&1; cat /srv/snc-data/s3-tls-cost2.sudo.txt
sudo -n bench/root_prep.sh /srv/snc-data/s3-tls-cost2
```
It must end with `ROOT STEP OK`, with the governor line `72 performance` and `numa_balancing 0` above it. Stop and
report otherwise.

## 3. Build OpenSSL 3.5.10 and SNC (Claude Code)
`tools/build_openssl.sh` checks upstream for a newer 3.5 release and for advisories, and fails closed.
```bash
cd "$(git rev-parse --show-toplevel)"; O=$HOME/openssl-3.5.10
tools/build_openssl.sh "$O" > /srv/snc-data/s3-tls-cost2.openssl.log 2>&1 || echo "OPENSSL BUILD FAILED"
"$O/bin/openssl" version
rm -rf build-s3; cmake -S . -B build-s3 -DCMAKE_BUILD_TYPE=RelWithDebInfo -DOPENSSL_ROOT_DIR="$O" > /dev/null \
  && cmake --build build-s3 -j 16 --target snc_server net_bench > /dev/null && echo "BUILD OK"
for b in snc_server net_bench; do ldd build-s3/$b | grep -E 'libssl|libcrypto' && echo "DYNAMIC OPENSSL: $b"; done
build-s3/snc_server --versions; git status --short
git rev-parse HEAD > /srv/snc-data/s3-tls-cost2.commit.txt; cat /srv/snc-data/s3-tls-cost2.commit.txt
```
Stop and report if `OPENSSL BUILD FAILED` is printed, `openssl version` does not print `OpenSSL 3.5.10`, or `BUILD OK`
is missing, `DYNAMIC OPENSSL` is printed, `--versions` does not start with `OpenSSL 3.5.10`, or `git status` lists
anything (and show the last 30 lines of `/srv/snc-data/s3-tls-cost2.openssl.log` if OpenSSL failed).

## 4. Run (Claude Code)
```bash
APPROVED=<the full SHA from cody's paste line>
cd "$(git rev-parse --show-toplevel)"; mkdir /srv/snc-data/s3-tls-cost2
OPENSSL35=$HOME/openssl-3.5.10/bin/openssl taskset -c 8 python3 bench/tls_cost.py build-s3 /srv/snc-data/s3-tls-cost2.out \
  --approved "$APPROVED" --reps 7 --seconds 10 --flood --server-cpus 2,4 --server-mask 2,4,10,12 --bench-cpu 6 \
  --data-root /srv/snc-data/s3-tls-cost2 --flood-rate 11600 > /srv/snc-data/s3-tls-cost2.run.log 2>&1; echo "runner exit $?"
grep -c '"rep"' /srv/snc-data/s3-tls-cost2.run.log; grep VERDICT /srv/snc-data/s3-tls-cost2.run.log || echo "INCOMPLETE"
```
Expect `runner exit 0`, 28 rep lines and a `VERDICT` line. `runner exit 3` means INCOMPLETE: the reasons follow the
`INCOMPLETE:` line. Go on to step 5 either way.

## 5. Push the results (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; R=bench/results/r640-s3-tls-cost-2; mkdir -p "$R"
for f in run.log host.txt idle.txt sudo.txt commit.txt; do
  cp "/srv/snc-data/s3-tls-cost2.$f" "$R"/ || echo "INCOMPLETE: no s3-tls-cost2.$f" | tee -a "$R/INCOMPLETE"; done
cp -r /srv/snc-data/s3-tls-cost2.out/logs "$R"/ 2>/dev/null
cp /srv/snc-data/s3-tls-cost2.out/tls_cost.json "$R"/ 2>/dev/null || echo "INCOMPLETE: no tls_cost.json" | tee "$R/INCOMPLETE"
grep -q '^VERDICT {"tls": "[PF]' "$R/s3-tls-cost2.run.log" \
  || { echo "INCOMPLETE: no PASS/FAIL verdict"; grep -A40 '^INCOMPLETE' "$R/s3-tls-cost2.run.log"; } | tee -a "$R/INCOMPLETE"
tail -n 40 /srv/snc-data/s3-tls-cost2.openssl.log > "$R/openssl.tail.txt"; lscpu > "$R/lscpu.txt"
git checkout -b r640-s3-tls-cost-2 && git add "$R" && git commit -q -m "R640 S3-TLS-2: TLS cost on the client port, with and without a handshake flood" \
  && git push -u origin r640-s3-tls-cost-2 && echo "PUSHED"
grep VERDICT "$R/s3-tls-cost2.run.log"; cat "$R/INCOMPLETE" 2>/dev/null
```
Report `PUSHED`, the `VERDICT` line and any `INCOMPLETE` reasons. Then `git checkout main` so the next card starts from main. Leave
`/srv/snc-data/s3-tls-cost2*` and `build-s3/` in place.
