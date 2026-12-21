#!/bin/sh
# Starts one snc_witness as a lone node's lease authority (docs/AFR_LEASE_BLOCKS_FIRST_START.md LB-3), its state
# in /var/tmp/snc-authority (never on a device a durability check replays), and prints SNC_SERVER_ARGS=...
# for $GITHUB_ENV or eval. Usage: tools/ci_lease_authority.sh BUILD_DIR [PORT]
set -eu
B=$1; P=${2:-7499}; W=/var/tmp/snc-authority
mkdir -p "$W"
[ -e "$W/w.state" ] || NEW="--new-state 1"
nohup "$B/snc_witness" --port "$P" --state "$W/w.state" ${NEW:-} > "$W/w.log" 2>&1 &
for _ in $(seq 100); do
  if ID=$("$B/snc_ctl" --control "127.0.0.1:$P" lease-authority 2>/dev/null); then
    echo "SNC_SERVER_ARGS=--leases 127.0.0.1:$P --lease-authority $ID"
    exit 0
  fi
  sleep 0.1
done
cat "$W/w.log" >&2
exit 1
