#!/bin/bash
# Root part of an R640 screen card (docs/r640/TB_SCREEN_OUTBOX.md step 2), run by
# cody in his own terminal as `sudo bench/root_prep.sh SCRATCH ID...` (SCRATCH ending
# in -s gets the UTC time appended here, so no date expansion has to survive a paste), so the
# password is typed only at sudo's prompt: host settings (SCRATCH.host.txt),
# blktrace, the 10 s idle baseline (SCRATCH.idle.txt), and bench/blk_sample.sh
# started detached when IDs are given.
set -euo pipefail
cd "$(dirname "$0")/.."
S=${1:-}; shift || true
case "$S" in *-s) S=$S$(date -u +%Y%m%dT%H%M);; esac
[[ $S =~ ^/srv/snc-data/[a-z0-9-]+(-s[0-9]{8}T[0-9]{4})?$ ]] || { echo "bad session prefix: '$S'" >&2; exit 2; }
for id in "$@"; do [[ $id =~ ^[A-Z][A-Z0-9-]*$ ]] || { echo "bad sampler ID: '$id'" >&2; exit 2; }; done
! pgrep -f '^/bin/bash bench/blk_sample.sh' > /dev/null || { echo "a blk_sample.sh is already running" >&2; exit 2; }
[ "$(id -u)" -eq 0 ] || { echo "run with sudo" >&2; exit 2; }
for p in "$S" "$S.idle.txt" "$S.host.txt" "$S.blk.log"; do [ ! -e "$p" ] || { echo "$p exists: earlier screen" >&2; exit 2; }; done
echo performance | tee /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor > /dev/null
sysctl -qw kernel.numa_balancing=0
command -v blktrace > /dev/null || DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends blktrace
mountpoint -q /sys/kernel/debug || mount -t debugfs none /sys/kernel/debug
SRC=$(findmnt -no SOURCE /srv/snc-data); P=$(lsblk -no PKNAME "$SRC" | head -1); DEV=/dev/${P:-${SRC#/dev/}}
lsblk -dno NAME,MODEL,SIZE,ROTA "$DEV"
lsblk -dno MODEL "$DEV" | grep -q ARFX3840 || { echo "$DEV is not the ARFX3840 data SSD" >&2; exit 1; }
t=$(mktemp -d)
(cd "$t" && blktrace -d "$DEV" -w 10 -o trace > /dev/null)
blkparse -q -i "$t/trace" -f '%a %d %C\n' |
  awk '$1 == "Q" { n++; if ($2 ~ /F/) { f++; by[$3]++ } }
       END { printf "queued %d\nflush_or_fua %d\n", n, f; for (c in by) printf "by %s %d\n", c, by[c] }' > "$S.idle.txt"
rm -rf "$t"
[ $# -eq 0 ] || { setsid nohup bench/blk_sample.sh "$S" "$DEV" "$@" > "$S.blk.log" 2>&1 < /dev/null & sleep 2; }
echo "idle baseline:"; cat "$S.idle.txt"
{ uname -r; sort /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor | uniq -c
  echo "numa_balancing $(cat /proc/sys/kernel/numa_balancing)"; } | tee "$S.host.txt"
[ $# -eq 0 ] || pgrep -f '^/bin/bash bench/blk_sample.sh' > /dev/null || { echo "SAMPLER NOT RUNNING" >&2; exit 1; }
echo "ROOT STEP OK, session $S${1:+, sampler waiting for the runner}"
