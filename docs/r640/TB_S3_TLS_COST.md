# R640 card S3-TLS: TLS cost on the client port, with and without a handshake flood

**Time: about 25 minutes**: OpenSSL build about 5, SNC build about 5, the runs about 10 (7 reps of 4 modes, 10 s each).

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS. Run exactly these steps,
in order, and nothing else. Run every block with the Bash timeout set to 600000 ms. Do not change any flag, CPU or
limit, and do not rerun a step that reported a result. If a step says stop, stop and report the output.

**Authorization.** cody said yes on 2026-12-17 00:42 UTC to this run, the R640 run of PR #357's flood-cost question
(port authentication S3, `docs/PORT_AUTHENTICATION_DESIGN.md` sections 9, 13 and 19). This card runs only when cody
hands it over.

**Why.** On the 4-vCPU dev VM, TLS met the section 9 limits without a flood but not under a ClientHello flood (0.68x
throughput, 4.1x p99 against plain under the same flood), and that VM cannot tell TLS cost from a CPU shortage: the
flood generator, the handshake thread and the client shared 4 CPUs. Here every party has its own core.

**Frozen before results (method and limits).**
- Code: the commit this card is in (PR #357 head; step 1 checks it), RelWithDebInfo, OpenSSL 3.5.10 built by
  `tools/build_openssl.sh` into `$HOME/openssl-3.5.10`.
- Runner: `bench/tls_cost.py --reps 7 --seconds 10 --flood --server-cpus 2,4 --server-mask 2,4,10,12 --bench-cpu 6
  --data-root /srv/snc-data/s3-tls-cost`, itself under `taskset -c 8`. All CPUs on NUMA node 0 (even CPUs), with the
  data SSD and NIC. One snc_server per rep and mode, 2 shards pinned to CPUs 2 and 4, its other threads (the TLS
  handshake thread among them) on 10 and 12; net_bench closed loop, 1 thread on CPU 6, depth 12, durable deposits,
  100,000 objects; the flood (silent TCP and ClientHellos from 127.0.0.2-9, two threads) from the runner on CPU 8.
  Modes in each rep, in order: plain, TLS, plain+flood, TLS+flood.
- Gates (section 9, unchanged), on the medians of the 7 reps: **G1** TLS vs plain and **G2** TLS+flood vs
  plain+flood (M4), each PASS when throughput is at least 0.90x and p99 at most 1.10x, else FAIL. The runner prints
  `VERDICT` and writes it to `tls_cost.json`, with each mode's min, max and coefficient of variation, and the server
  threads' CPUs and CPU ticks halfway through each flood rep (the handshake thread must be on 10 or 12).
- Scope: the flood comes from 8 addresses, so with at most 4 handshakes per address it holds at most 32 of the 64
  stranger slots: the flood does not exhaust the pool, and G2 measures cost, not admission. A flood from 64 or more addresses fills it and locks out
  new clients (Duet, PR #357 round 1); that limit is recorded in design section 19 and not measured here.
- One run counts. A runner error or a stop before `VERDICT` is `INCOMPLETE`; nothing is rerun without a new card.

**Root.** Under cody's decision of 2026-12-06 (`docs/r640/README.md`, Root), step 2 is run by Claude Code itself
with `sudo -n`, and its evidence records `sudo -n -l` and `ls -l bench/root_prep.sh`.

**Writes.** `$HOME/openssl-3.5.10` (if missing), `build-s3/` in the checkout, `/srv/snc-data/s3-tls-cost` (one
server data directory at a time, each removed after its rep) and files next to it, and the results directory in the
repo, pushed to branch `r640-s3-tls-cost`. Nothing else under `/srv/snc-data` is touched.

**Safe to stop** at any point: each finished rep is a line in `/srv/snc-data/s3-tls-cost.run.log`; run step 5 to push
what exists, marked `INCOMPLETE`.

## 1. Check the commit, nothing running, room and build tools (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git log --oneline -1 \
  && grep -q "card S3-TLS" docs/r640/TB_S3_TLS_COST.md && grep -q -- "--server-mask" bench/tls_cost.py && echo "card current"
git remote get-url origin; findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data
for p in /srv/snc-data/s3-tls-cost /srv/snc-data/s3-tls-cost.run.log bench/results/r640-s3-tls-cost; do test -e "$p" && echo "EARLIER RUN EXISTS: $p"; done
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|postgres|fio|blktrace'; pgrep -af '^python3 bench/'; } || echo "nothing running"
command -v perl make gcc g++ cmake python3 git > /dev/null && echo "tools ok"; nproc; lscpu | grep -E '^NUMA node[01] CPU'
```
Stop and report if `git status` lists any change, `card current` is missing, the remote is not
codypendant/SNC-server-OS, `/srv/snc-data` is not a mounted device, less than 20 GB is free there, `EARLIER RUN
EXISTS` is printed, anything is running, `tools ok` is missing, or NUMA node 0 is not the even CPUs.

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
cmake -S . -B build-s3 -DCMAKE_BUILD_TYPE=RelWithDebInfo -DOPENSSL_ROOT_DIR="$O" > /dev/null \
  && cmake --build build-s3 -j 16 --target snc_server net_bench > /dev/null && echo "BUILD OK"
git rev-parse HEAD > /srv/snc-data/s3-tls-cost.commit.txt; cat /srv/snc-data/s3-tls-cost.commit.txt
```
Stop and report if `OPENSSL BUILD FAILED` is printed, `openssl version` does not print `OpenSSL 3.5.10`, or `BUILD OK`
is missing (and show the last 30 lines of `/srv/snc-data/s3-tls-cost.openssl.log` if OpenSSL failed).

## 4. Run (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; mkdir /srv/snc-data/s3-tls-cost
OPENSSL35=$HOME/openssl-3.5.10/bin/openssl taskset -c 8 python3 bench/tls_cost.py build-s3 /srv/snc-data/s3-tls-cost.out \
  --reps 7 --seconds 10 --flood --server-cpus 2,4 --server-mask 2,4,10,12 --bench-cpu 6 \
  --data-root /srv/snc-data/s3-tls-cost > /srv/snc-data/s3-tls-cost.run.log 2>&1; echo "runner exit $?"
grep -c '"rep"' /srv/snc-data/s3-tls-cost.run.log; grep VERDICT /srv/snc-data/s3-tls-cost.run.log || echo "INCOMPLETE"
```
Expect `runner exit 0`, 28 rep lines and a `VERDICT` line. Go on to step 5 either way.

## 5. Push the results (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; R=bench/results/r640-s3-tls-cost; mkdir -p "$R"
cp /srv/snc-data/s3-tls-cost.run.log /srv/snc-data/s3-tls-cost.host.txt /srv/snc-data/s3-tls-cost.idle.txt \
  /srv/snc-data/s3-tls-cost.sudo.txt /srv/snc-data/s3-tls-cost.commit.txt "$R"/
cp /srv/snc-data/s3-tls-cost.out/tls_cost.json "$R"/ 2>/dev/null || echo "INCOMPLETE: no tls_cost.json" | tee "$R/INCOMPLETE"
tail -n 40 /srv/snc-data/s3-tls-cost.openssl.log > "$R/openssl.tail.txt"; lscpu > "$R/lscpu.txt"
git checkout -b r640-s3-tls-cost && git add "$R" && git commit -q -m "R640 S3-TLS: TLS cost on the client port, with and without a handshake flood" \
  && git push -u origin r640-s3-tls-cost && echo "PUSHED"
grep VERDICT "$R/s3-tls-cost.run.log"
```
Report `PUSHED` and the `VERDICT` line. Then `git checkout main` so the next card starts from main. Leave
`/srv/snc-data/s3-tls-cost*` and `build-s3/` in place.
