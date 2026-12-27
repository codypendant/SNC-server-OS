#!/bin/sh
# Runs a command in a network namespace of its own, as the calling user: these suites open and close enough
# loopback connections to fill a hosted runner's connection table (docs/TEST_MIGRATE_CONNECTION_CHURN.md).
# Usage: own_net.sh COMMAND...
exec sudo -E env "PATH=$PATH" unshare -n sh -c \
  'ip link set lo up && exec setpriv --reuid="$SUDO_UID" --regid="$SUDO_GID" --clear-groups "$@"' sh "$@"
