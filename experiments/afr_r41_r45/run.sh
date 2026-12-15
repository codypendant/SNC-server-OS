#!/bin/sh
# Usage: run.sh BUILD [PRE279_BUILD]   (BUILD = cmake build dir of the checkout; rust/ built with cargo --release)
set -u
here=$(cd "$(dirname "$0")" && pwd)
export SNC_BUILD=$(cd "$1" && pwd)
cd "$here"
echo "== F3 / AFR-R-41 unread answers";  python3 f3_unread.py 10 6; python3 f3_unread.py 40 6
echo "== F4 / AFR-R-42 stray connects";  python3 f4_stray_connect.py 0; python3 f4_stray_connect.py
echo "== F5a / AFR-R-43 half-close";     python3 f5a_halfclose.py 20
echo "== F5b / AFR-R-44 short prefix";   python3 f5b_seq_short.py
echo "== F6 / AFR-R-45 misdirected --standby"; python3 f6_misdirected_standby.py
if [ $# -gt 1 ]; then
  echo "== F6 on the build before #279"; SNC_BUILD=$(cd "$2" && pwd) python3 f6_misdirected_standby.py
fi
echo "== Rust server";                   python3 rust_check.py
