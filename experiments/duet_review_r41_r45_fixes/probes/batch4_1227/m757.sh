#!/bin/bash
# usage: m757.sh <name> <sed-expr on src/core/engine.cpp>
cd /tmp/duet757/w757
git checkout -q -- src/core/engine.cpp
sed -i "$2" src/core/engine.cpp
git diff --stat -- src/core/engine.cpp | tail -n1
git diff -- src/core/engine.cpp > /tmp/duet757/out/probes/mutant757_$1.diff
cmake --build build -j2 --target test_persistence > /tmp/duet757/out/probes/mutant757_$1.build.log 2>&1 || { echo BUILD FAIL; exit 1; }
for i in 1 2; do ./build/test_persistence > /tmp/duet757/out/probes/mutant757_$1.run$i.log 2>&1; echo "$1 run$i exit=$? $(grep -m1 -i 'fail\|check' /tmp/duet757/out/probes/mutant757_$1.run$i.log | head -c 200)"; done
git checkout -q -- src/core/engine.cpp
