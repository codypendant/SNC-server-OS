#!/usr/bin/env bash
# Runs an in-process test binary with mutual TLS on (SNC_TEST_TLS_DIR), on a
# throwaway CA: replication, seeds and node links then go through TLS.
set -euo pipefail
dir=$(mktemp -d /tmp/snc-tlsvar.XXXXXX)
trap 'rm -rf "$dir"' EXIT
tools=$(cd "$(dirname "$0")/../tools" && pwd)
"$tools/snc_certs.sh" ca "$dir/ca" lab >/dev/null
"$tools/snc_certs.sh" issue "$dir/ca" member node >/dev/null
"$tools/snc_certs.sh" issue "$dir/ca" client app >/dev/null
SNC_TEST_TLS_DIR=$dir/ca/node "$@"
