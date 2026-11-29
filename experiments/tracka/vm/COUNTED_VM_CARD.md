# Track A card: the counted runs (step 1 and step 2) on the dedicated VM

This card is for cody. It runs Track A's counted step-1 matrices, then the counted step-2 matrices. It runs under cody's P-A and the frozen `bench/results/dc1-tracka/CRITERIA.md` (`8a0f787`).

**Ready to run.** Codex approved PR #204 (revision 3, 2026-11-29), and the campaign implementation is frozen at the merge commit below. The freeze and its component hashes are recorded in `bench/results/dc1-tracka/FREEZES.md`.

| Item | Value |
|---|---|
| Frozen commit | `69b7fc951d2856bf92798eb67e9e234c97354d2e` |
| Arms, in order | Step 1: SNC (94 S-M runs, because A09 and A10 cannot run on it), DBOS, Restate, Temporal, LangGraph (114 runs each). Step 2: dbos-s2r, restate-s2r, temporal-s2, langgraph-s2r (114 runs each) |
| Seeds | Every row of the frozen matrix (sha256 `73b285ff…`), in order. The seed string is `tracka:<frozen commit>:<point>:<i>`. Nothing is reselected; an invalid run is repeated once with the same seed |
| Caps | 5 min per run and 3 h per arm. The **30 VM-hour hard budget** is counted from the moment the VM ledger is written (first line below), minus a 0.5 h margin. When it runs out, every remaining row is UNRESOLVED |
| Expected time | about 14 h; the budget stops it at 29.5 VM hours |
| Restarts | after a reboot, start it again. Finished runs are kept, and the budget keeps counting while the VM is down |

## 1. Create the VM

Create a fresh VM at any cloud provider:
- Ubuntu 24.04 LTS, x86-64;
- 8 vCPU and 32 GB RAM;
- a local SSD of at least 100 GB.

**Network.** It needs outbound HTTPS to these hosts, and nothing inbound except SSH:
- github.com and objects.githubusercontent.com;
- conda.anaconda.org;
- pypi.org and files.pythonhosted.org;
- sh.rustup.rs and static.rust-lang.org;
- index.crates.io and static.crates.io.

Run nothing else on the VM while the campaign runs.

## 2. Set up and start

Log in as root over SSH as soon as the VM is up, then paste this block exactly as written:

```bash
mkdir -p /srv && { [ -f /srv/tracka-budget.json ] || echo "{\"vm_started\": $(date +%s)}" > /srv/tracka-budget.json; }
apt-get update -q && apt-get install -y -q git curl bzip2 xz-utils build-essential tmux
id pgrun >/dev/null 2>&1 || useradd -m pgrun
command -v rustup >/dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y -q --default-toolchain none
cd /srv && { [ -d snc ] || git clone -q https://github.com/codypendant/SNC-server-OS.git snc; }
cd /srv/snc && git fetch -q origin && git checkout -q 69b7fc951d2856bf92798eb67e9e234c97354d2e && git log --oneline -1
[ -x /opt/ar1/bin/postgres ] || AR1_ENV=/opt/ar1 bash experiments/ar1/setup.sh
for D in experiments/tracka/arms/dbos experiments/tracka/arms/dbos-s2r; do [ -x $D/.venv/bin/python ] || { /opt/ar1/bin/python3 -m venv $D/.venv && $D/.venv/bin/pip install -q --require-hashes -r $D/requirements.lock; }; done
git status --porcelain experiments bench; echo "(nothing above this line means clean)"
cat > /srv/tracka.sh <<'EOF'
#!/bin/bash
export TRACKA_69b7fc951d2856bf92798eb67e9e234c97354d2e_EXPECT=69b7fc951d2856bf92798eb67e9e234c97354d2e TRACKA_RUNS=/srv/tracka-runs HOME=/root PATH=/root/.cargo/bin:$PATH
cd /srv/snc/experiments/tracka && exec /opt/ar1/bin/python3 -m tracka.campaign /srv/tracka-out /srv/tracka-budget.json >> /srv/tracka.log 2>&1
EOF
chmod +x /srv/tracka.sh && tmux new -d -s tracka /srv/tracka.sh && echo started
```

You should see:
- `postgres (PostgreSQL) 18.7`;
- nothing between the `git log` line and "(nothing above this line means clean)";
- `started` on the last line.

You can log out once you see that. The campaign keeps running inside tmux.

## 3. Check progress (any time)

```bash
tail -3 /srv/tracka.log; for f in /srv/tracka-out/*.jsonl; do echo "$f $(wc -l < $f)"; done
```

If the VM rebooted, start it again with `tmux new -d -s tracka /srv/tracka.sh`.

## 4. When it ends

It has ended when `tmux ls` no longer shows `tracka`. The last log line starts with one of two words:
- `done`: every arm exited cleanly and every matrix row has a verdict;
- `INCOMPLETE`: an arm failed, or rows are missing. Missing rows are counted as UNRESOLVED in `summary.json`. Do not restart it after an `INCOMPLETE`; send the results as they are.

Either way, pack the results:

```bash
tail -1 /srv/tracka.log | cut -c1-200; tar czf /root/tracka.tgz -C /srv tracka-out tracka-runs tracka.log tracka-budget.json && ls -l /root/tracka.tgz
```

Copy `/root/tracka.tgz` to your computer, for example with `scp root@<vm address>:/root/tracka.tgz .`, and upload it in the thread.

Keep the VM afterwards. The performance runs reuse it and its budget ledger `/srv/tracka-budget.json`.

## What the driver does

`python -m tracka.campaign` runs `tracka.batch` for each arm, in the order above. It then writes `summary.json`, which records:
- each arm's exit status;
- whether the arm is complete;
- its verdict counts;
- the rows counted as UNRESOLVED because they are missing;
- the VM hours used.

It exits 1 unless every arm is complete.

For each arm, `tracka.batch` does the following:

1. **It refuses to run** unless all of these hold:
   - the checkout is exactly the frozen commit;
   - Track A's code, the matrix and CRITERIA.md have no local changes;
   - the matrix hash is the frozen one.
2. **It writes a manifest**, recording:
   - the commit and the seed prefix;
   - tree hashes of the arm, the harness and the checker;
   - the hashes of the matrix, INTERFACES, the policy and CRITERIA;
   - the PostgreSQL, Python and kernel versions, and the installed packages.
3. **It builds the arm**, unless the budget has already run out. The Restate and Temporal server binaries are hash-checked.
4. **It runs every matrix row:**
   - one run at a time;
   - an invalid run is repeated once with the same seed;
   - a run over 5 minutes is UNRESOLVED;
   - once the arm's 3 h cap or the VM budget is reached, the remaining rows are UNRESOLVED.
5. **It checks each run** with the checker and records the verdict.

The driver decides nothing. Results are judged afterwards under CRITERIA.md.
