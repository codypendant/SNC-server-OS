#!/bin/bash
# usage: run_mut.sh NAME [ENV=VAL ...]
name=$1; shift
cd /tmp/duet829/w829
env "$@" timeout 900 python3 tests/test_witness_hardening.py /tmp/duet829/wm/build h7_file_durability_fatal > /tmp/duet829/out/probes/m829_$name.txt 2>&1
echo "$name exit $?"
python3 - "$name" <<'PY'
import json,sys
for l in open(f'/tmp/duet829/out/probes/m829_{sys.argv[1]}.txt'):
    if l.startswith(('PASS h7','FAIL h7')):
        d=json.loads(l.split(' ',2)[2])
        print(l.split()[0], [(c['step'],c['request'],c['ok'],c['reply'][:12],c['exit'],c.get('propose_ms'),c.get('others_accepted'),c.get('slow_runs_ms')) for c in d.get('cases',[]) if c['request']=='PROPOSER'] or d)
PY
