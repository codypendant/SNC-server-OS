# R640 card TB-ID: Track B executable and configuration identity

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS (every block starts with
`cd "$(git rev-parse --show-toplevel)"`, so the path and the user are whatever that checkout uses). Run exactly these steps, in order, and nothing else. Run every block with the Bash
timeout set to 600000 ms. Do not tune anything, change any flag, or run any benchmark. If a step fails, stop and report
the output.

**Why.** `CRITERIA.md` (frozen, `docs/handoff/TRACK_B_Criteria_Freeze.md`) requires the R640 to run the same
executables and configurations that passed durability qualification on the GitHub VMs. `bench/r640_identity.py` runs
`bench/identity.py --config ID` for all 36 tuning configurations under the environment the qualification gave each,
then `identity.py compare` against that configuration's VM record (`bench/results/dc1-trackb/qualification/ID.json`).
Only the checked-out commit and the locally built `c++`, `resp_bench sha256` and `snc-restate sha256` may differ.

**Not in this card.** The per-configuration `blktrace` sample is taken at each configuration's first R640 run. TB-1 is a
separate card (`docs/r640/TB1_RESTATE_PROBE_READ.md`), run only after this one reports 36 of 36.

**Writes.** PostgreSQL 18.7 packages (no cluster is created, nothing is started), Restate 1.8.1 and resp_bench builds in
the checkout, a scratch directory `/srv/snc-data/dc1-tbid`, and the results in the repo. Do not touch the old VMFS HDD
or any other device.

## 1. Update and check nothing is running
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main && git pull --ff-only \
  && git log --oneline -1 && git merge-base --is-ancestor 833ef2280d597f409bf12537087f1914e6444fbc HEAD && echo "freeze present" \
  && test -f bench/r640_identity.py && echo "card current"
git remote get-url origin; test -O .git && echo "checkout owned by $(id -un)"; command -v pkg-config || echo "NO pkg-config"
lsb_release -cs; findmnt /srv/snc-data
pgrep -af '[s]nc_server|[n]et_bench|[r]esp_bench|[r]estate|[p]ostgres|[f]io( |$)' || echo "nothing running"
test -e /srv/snc-data/dc1-tbid && echo "EARLIER SCRATCH EXISTS" || echo "scratch free"
```
Stop and report if `git status` lists any change, the checkout or pull fails, `freeze present` or `card current` is
missing, the remote is not codypendant/SNC-server-OS, the checkout is not owned by this user, the release is not `noble`, `/srv/snc-data` is not a mounted device, anything is running, or the scratch
directory exists.

## 2. Rust toolchain (user-local, only if missing)
```bash
test -x ~/.cargo/bin/cargo || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none --no-modify-path
~/.cargo/bin/rustup --version
```

## 3. PostgreSQL 18.7 at the pinned versions, with no cluster
`create_main_cluster = false` stops the package from creating and starting a server; `pg_conftool` must report it off
before PostgreSQL is installed. apt runs non-interactively, so no prompt can swallow pasted lines. The five packages
are held at the pinned versions afterwards.
```bash
cd "$(git rev-parse --show-toplevel)" && export DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=l \
  && sudo -E apt-get update -q && sudo -E apt-get install -y -q -o Dpkg::Options::=--force-confold postgresql-common pkg-config \
  && { grep -q '^create_main_cluster = false' /etc/postgresql-common/createcluster.conf \
       || echo 'create_main_cluster = false' | sudo tee -a /etc/postgresql-common/createcluster.conf; } \
  && pg_conftool /etc/postgresql-common/createcluster.conf show -bs create_main_cluster
```
Stop and report unless the last line printed is `off`.
```bash
cd "$(git rev-parse --show-toplevel)" && export DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=l
V=$(python3 -c "import json; print(json.load(open('bench/results/dc1-trackb/pins.json'))['postgresql-18'])")
L=$(python3 -c "import json; print(json.load(open('bench/results/dc1-trackb/pins.json'))['libpq5'])")
sudo -E /usr/share/postgresql-common/pgdg/apt.postgresql.org.sh -y \
  && { apt-cache show "postgresql-18=$V" "libpq5=$L" > /dev/null 2>&1 || {
       echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] https://apt-archive.postgresql.org/pub/repos/apt noble-pgdg-archive main" \
         | sudo tee /etc/apt/sources.list.d/pgdg-archive.list && sudo -E apt-get update -q; }; } \
  && sudo -E apt-get install -y -q --allow-downgrades -o Dpkg::Options::=--force-confold "postgresql-18=$V" \
       "postgresql-client-18=$V" "postgresql-18-jit=$V" "libpq5=$L" "libpq-dev=$L" \
  && sudo apt-mark hold postgresql-18 postgresql-client-18 postgresql-18-jit libpq5 libpq-dev
dpkg-query -W postgresql-18 postgresql-client-18 postgresql-18-jit libpq5 libpq-dev
pg_lsclusters; pgrep -af '[p]ostgres' || echo "no postgres running"
```
Stop and report if the install fails, a version differs from `pins.json`, `pg_lsclusters` lists a cluster, or a postgres
process runs.

## 4. Build (Restate 1.8.1 is checked by sha256 in build.sh)
`-U '*LIBPQ*'` makes CMake look for the newly installed libpq again. CMake finds libpq through `pkg-config` (step 3
installs it); without it resp_bench builds without libpq and `ldd` below shows none.
```bash
cd "$(git rev-parse --show-toplevel)" && command -v pkg-config
bench/restate/build.sh && bench/restate/bin/restate-server --version
test -f build/CMakeCache.txt || cmake -S . -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake -S . -B build -U '*LIBPQ*' && cmake --build build -j 8 --target resp_bench
ldd build/resp_bench | grep libpq; ls -l build/resp_bench bench/restate/target/release/snc-restate
git status --short; echo "status checked"
```
Stop and report if a build fails, `ldd` shows no libpq, or `git status` lists anything.

## 5. Identity of all 36 configurations
```bash
cd "$(git rev-parse --show-toplevel)"; S=/srv/snc-data/dc1-tbid
if test -e "$S"; then echo "EARLIER SCRATCH EXISTS, stop"; else
  python3 bench/r640_identity.py "$S" /usr/lib/postgresql/18/bin > /srv/snc-data/dc1-tbid.log 2>&1
  echo "exit $?" >> /srv/snc-data/dc1-tbid.log
  { date -u; uname -r; lsb_release -ds; git log --oneline -1; } > "$S/env.txt"
fi
cat /srv/snc-data/dc1-tbid.log
```

## 6. Keep the evidence and report
```bash
cd "$(git rev-parse --show-toplevel)"; R=bench/results/dc1-trackb/tbid-r640
mkdir -p "$R" && cp /srv/snc-data/dc1-tbid/* /srv/snc-data/dc1-tbid.log "$R/" \
  && git checkout -b r640-dc1-tbid && git add "$R" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
  commit -m "dc1 TB-ID: R640 identity of the 36 Track B configurations" && git push -u origin r640-dc1-tbid
git checkout main
```
Report to cody:
- the full step-5 output (the last line says how many of 36 are ok);
- for any configuration not ok, its `.compare.txt` lines that start with `DIFF`;
- the step-3 `dpkg-query` lines;
- whether the push worked.

Do not interpret the results and do not change anything to make a configuration match.
