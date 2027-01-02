#!/bin/sh
# Runs a command in a network namespace of its own, as the calling user: these suites open and close enough
# loopback connections to fill a hosted runner's connection table (docs/TEST_MIGRATE_CONNECTION_CHURN.md).
# TMPDIR is passed by name because a setuid program such as sudo starts without it.
# The usual soft limit of 1,024 open files is fewer than these suites hold at once.
# Usage: own_net.sh COMMAND...
exec sudo -E env "PATH=$PATH" "TMPDIR=${TMPDIR:-/tmp}" unshare -n sh -c \
  'ulimit -Sn "$(ulimit -Hn)" && ip link set lo up && exec setpriv --reuid="$SUDO_UID" --regid="$SUDO_GID" --clear-groups "$@"' sh "$@"
