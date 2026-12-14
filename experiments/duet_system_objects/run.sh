#!/bin/sh
# System-object deletion investigation: one command, from a checkout of
# the pinned commit (the branch this file is on, based on main 61e5b3d):
#
#   sh experiments/duet_system_objects/run.sh
#
# Builds the pinned source four ways, each in its own git worktree under
# $OUT (default ./duet-sysobj-out), and runs every scenario on each:
#   base  the pinned source, unchanged
#   A     + poc/0001 (owner-side refusal of client DELETE of reserved types)
#   B     + poc/0002 (client-port refusal of INDEX on reserved indexes)
#   AB    + both
# The patches are proofs of concept, NOT authorized for production.
# Results: $OUT/results-<variant>.txt, then a summary of RESULT lines.
# VARIANTS="base AB" limits the set; JOBS sets the build parallelism.
# Needs (Ubuntu 24.04): build-essential cmake ninja-build python3 git
#   liburing-dev libxxhash-dev libmimalloc-dev. No root to run; loopback only.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
OUT=${OUT:-$PWD/duet-sysobj-out}
VARIANTS=${VARIANTS:-"base A B AB"}
JOBS=${JOBS:-$(nproc)}
PIN=61e5b3d7eb6e82a5f1b2d2733a8c97b330e1eb6b
mkdir -p "$OUT"
head=$(git -C "$repo" rev-parse HEAD)
echo "checkout HEAD $head; pinned main $PIN"
if ! git -C "$repo" diff --quiet "$PIN" HEAD -- src include tools tests CMakeLists.txt rust; then
  echo "WARNING: engine source differs from the pinned main $PIN; results may differ" >&2
fi
for v in $VARIANTS; do
  wt="$OUT/src-$v"; b="$OUT/build-$v"
  if [ ! -d "$wt" ]; then
    git -C "$repo" worktree add -q --detach "$wt" HEAD >/dev/null 2>&1
    case $v in
      A) git -C "$wt" apply "$here/poc/0001-poc-refuse-client-delete-of-reserved-types.patch" ;;
      B) git -C "$wt" apply "$here/poc/0002-poc-refuse-client-index-on-reserved-indexes.patch" ;;
      AB) git -C "$wt" apply "$here/poc/0001-poc-refuse-client-delete-of-reserved-types.patch"
          git -C "$wt" apply "$here/poc/0002-poc-refuse-client-index-on-reserved-indexes.patch" ;;
    esac
  fi
  cmake -S "$wt" -B "$b" -G Ninja -DCMAKE_BUILD_TYPE=Release >/dev/null
  ninja -C "$b" -j "$JOBS" snc_server snc_ctl snc_witness snc_load >/dev/null
  r="$OUT/results-$v.txt"
  {
    echo "variant $v; source $(git -C "$wt" rev-parse HEAD) + $(git -C "$wt" diff --stat | tail -1)"
    for s in s1_session_local s2_session_failover s3_slotstate s4_surface s5_seal_delete; do
      echo "== $s"
      SNC_BUILD="$b" SNC_TESTS="$wt/tests" timeout 900 python3 -I "$here/$s.py" 2>&1 || echo "($s exited $?)"
    done
  } > "$r"
  echo "-- $v"; grep -E "^RESULT|^SURFACE (DELETE|INDEX 0x8000000[12] )" "$r"
done
