#!/bin/sh
exec unshare -n sh -c 'python3 -I /tmp/duet746/out/probes/lo_up.py && exec "$@"' sh "$@"
