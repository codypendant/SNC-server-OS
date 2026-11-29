# Track A card: the counted runs (step 1 and step 2) on the dedicated VM

This card is for cody. It runs the counted step-1 matrices of Track A, then the counted step-2 matrices, under cody's P-A and the frozen
`bench/results/dc1-tracka/CRITERIA.md` (`8a0f787`).

**DRAFT.** It is not ready to run yet. It needs two things first: Codex's review of the package (the harness changes HC-1 to HC-7 and the adequacy results), and a frozen commit. Both `FREEZE` placeholders are filled in at that point.

| Item | Value |
|---|---|
| Frozen commit | `FREEZE` |
| Arms, in order | Step 1: SNC (94 S-M runs; A09 and A10 cannot run on it), DBOS, Restate, Temporal, LangGraph (114 runs each). Step 2: dbos-s2r, restate-s2r, temporal-s2, langgraph-s2r (114 runs each) |
| Caps | 5 min per run, 3 h per arm, both enforced by the driver |
| Expected time | about 14 h; at most 27 h at the caps |
| Restarts | after a reboot, start it again; finished runs are kept |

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

Log in as root over SSH, then paste this block as it is:

```bash
apt-get update -q && apt-get install -y -q git curl bzip2 xz-utils build-essential tmux
id pgrun >/dev/null 2>&1 || useradd -m pgrun
command -v rustup >/dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y -q --default-toolchain none
mkdir -p /srv && cd /srv
[ -d snc ] || git clone -q https://github.com/codypendant/SNC-server-OS.git snc
cd /srv/snc && git fetch -q origin && git checkout -q FREEZE && git log --oneline -1
[ -x /opt/ar1/bin/postgres ] || AR1_ENV=/opt/ar1 bash experiments/ar1/setup.sh
for D in experiments/tracka/arms/dbos experiments/tracka/arms/dbos-s2r; do [ -x $D/.venv/bin/python ] || { /opt/ar1/bin/python3 -m venv $D/.venv && $D/.venv/bin/pip install -q --require-hashes -r $D/requirements.lock; }; done
git status --porcelain experiments bench; echo "(nothing above this line means clean)"
cat > /srv/tracka-s1.sh <<'EOF'
#!/bin/bash
export TRACKA_FREEZE_EXPECT=FREEZE TRACKA_RUNS=/srv/tracka-runs TRACKA_OUT=/srv/tracka-s1 HOME=/root
/srv/snc/experiments/tracka/vm/step1.sh >> /srv/tracka-s1.log 2>&1
TRACKA_OUT=/srv/tracka-s2 TRACKA_ARMS="dbos-s2r restate-s2r temporal-s2 langgraph-s2r" /srv/snc/experiments/tracka/vm/step1.sh >> /srv/tracka-s1.log 2>&1
EOF
chmod +x /srv/tracka-s1.sh && tmux new -d -s s1 /srv/tracka-s1.sh && echo started
```

What you should see:
- `postgres (PostgreSQL) 18.7`;
- nothing between the `git log` line and "(nothing above this line means clean)";
- `started` on the last line.

After that you can log out; the campaign keeps running inside tmux.

## 3. Check progress (any time)

```bash
tail -3 /srv/tracka-s1.log; for f in /srv/tracka-s1/*.jsonl /srv/tracka-s2/*.jsonl; do echo "$f $(wc -l < $f)"; done
```

If the VM rebooted, start it again with `tmux new -d -s s1 /srv/tracka-s1.sh`. Each arm's 3 h cap is counted in wall time from that arm's start, so time the VM is down counts against it. Restart soon after a reboot.

## 4. When it ends

It is done when `tmux ls` no longer shows `s1` and the log's last line starts with `done` (the step-1 batch writes a `done` line in the middle too). Then pack the results:

```bash
tail -1 /srv/tracka-s1.log; tar czf /root/tracka-s1.tgz -C /srv tracka-s1 tracka-s2 tracka-runs tracka-s1.log && ls -l /root/tracka-s1.tgz
```

Copy `/root/tracka-s1.tgz` to your computer, for example with `scp root@<vm address>:/root/tracka-s1.tgz .`, and upload it in the thread.

Keep the VM afterwards. The performance runs reuse it, and its setup is already done.

## What the driver does

`experiments/tracka/vm/step1.sh` runs `tracka.batch` once per arm; it runs once for the step-1 arms and once for the step-2 arms. For each arm, `tracka.batch`:

1. **Refuses to run** unless the checkout is exactly the frozen commit, with no local changes to Track A's code, the matrix or CRITERIA.md.
2. **Writes a manifest:**
   - the commit;
   - tree hashes of the arm, the harness and the checker;
   - the hashes of the matrix, INTERFACES, the policy and CRITERIA;
   - the PostgreSQL, Python and kernel versions, and the installed packages.
3. **Builds the arm with its own build step.** The Restate and Temporal server binaries are hash-checked.
4. **Runs every matrix row:**
   - one run at a time;
   - an invalid run is repeated once with the same seed;
   - a run over 5 minutes is UNRESOLVED;
   - when the arm's 3 h cap is reached, the rest are UNRESOLVED.
5. **Checks each run with the checker** and records the verdict.

At the end, the driver writes `summary.json` with each arm's verdict counts. Results are judged afterwards under CRITERIA.md. Nothing in the driver decides the outcome.
