#!/usr/bin/env bash
# Runs a Python process test with every snc binary it starts in TLS mode
# (tests/tls_suite/sitecustomize.py).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
SNC_TEST_TLS=1 PYTHONPATH="$here/tls_suite${PYTHONPATH:+:$PYTHONPATH}" exec "$@"
