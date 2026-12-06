# R640 card TB-B2-OC: forensic check of the outbox runs that failed conservation (B2 Session A)

TB-B2-OC rev 3.

**Duration: about 20 minutes. No load, no outbox workers, nothing under the original runs is changed or deleted.**

Authorized by Codex's results review and cody (`docs/handoff/TRACK_B_B2_Codex_Results_Review.md`, Session A). It
cannot turn any run into a PASS.

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS. Run exactly these steps,
in order, every block as written with the Bash timeout set to 600000 ms. If a step fails, stop and report the output.

**What it answers.** Runs 003, 005 and 006 of OB-02 failed the conservation check with money missing
(`bench/results/dc1-trackb/B2_OUTBOX_RESULT.md`); run004, at the same rate as run003, passed it and is the control.
Each run's PostgreSQL data directory (`/srv/snc-data/dc1-b2-outbox/run00N-*/mnt/pg`) and client ack log (`acks`) are
kept. For each run: a sha256 manifest of the original data directory; a copy started without workers or load; in one
read-only snapshot, the account count, balance total, queued outbox count and total, and every balance and queued
credit; then `bench/outbox_reconcile.py` checks every account against the ack log (start + credits - debits of its
acknowledged transfers, queued credits counted). The manifests are taken again at the end and must match.
Balances plus queued credits equal to 1,001,024 x 10^12 supports net conservation only; the per-account check finds a
lost or duplicated credit even where they cancel in the total, unless both fall on the same account (balances carry no
per-operation identity, so no per-operation match is possible). A run is explained by queued credits iff its snapshot
line ends `t` and `short` = `over` = `missing_created` = 0; it is a confirmed loss iff `short_units` > 0 (a shortfall
below the in-doubt range); anything else is unresolved. A `missing_created` account is unresolved on its own: the ack
log has a `c` line for every create reply, errors included.

**Safe to stop.** Between steps. A failed or stopped step 3 is not rerun without a new revision.

## 1. Update and check (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main \
  && git pull --ff-only && git log --oneline -1 && grep -q "TB-B2-OC rev 3" docs/r640/TB_B2_OUTBOX_CHECK.md && echo "card current"
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|psql'
  pgrep -af '^python3 .*bench/'; } || echo "nothing running"
ls -d /srv/snc-data/dc1-b2-outbox/run00[3456]-*/mnt/pg /srv/snc-data/dc1-b2-outbox/run00[3456]-*/acks; df -BG --output=avail /srv/snc-data
test -e /srv/snc-data/dc1-b2-outbox-check && echo "CHECK DIR EXISTS" || echo "new check dir"
```
Stop and report if `git status` lists any change, if any of `card current`, `nothing running` and `new check dir` is
missing, if four `pg` directories and four `acks` files (run003 to run006) are not listed, or if less than 20 GB is
free.

## 2. Manifests of the originals (Claude Code)
```bash
C=/srv/snc-data/dc1-b2-outbox-check; mkdir "$C" && for d in /srv/snc-data/dc1-b2-outbox/run00[3456]-*; do
  r=$(basename "$d"); realpath "$d" >> "$C/origins.txt"; (cd "$d" && find mnt/pg acks -type f -print0 | sort -z | xargs -0 sha256sum) > "$C/$r.manifest" \
    || { echo "$r MANIFEST FAILED"; break; }
  echo "$r $(wc -l < "$C/$r.manifest") files"
done
```
Stop and report unless four lines `RUN N files` are printed.

## 3. Copy, snapshot, reconcile, one run per block (Claude Code)
Run this block four times: first as written (`N=3`), then with only its first line changed to `N=4`, `N=5`, `N=6`.
```bash
N=3
cd "$(git rev-parse --show-toplevel)"; C=/srv/snc-data/dc1-b2-outbox-check; PG=/usr/lib/postgresql/18/bin
for d in /srv/snc-data/dc1-b2-outbox/run00$N-*; do
  r=$(basename "$d"); cp -a "$d/mnt/pg" "$C/$r" || { echo "$r COPY FAILED"; break; }
  "$PG/pg_ctl" -D "$C/$r" -l "$C/$r.log" -w -t 300 -o "-p 55432 -c listen_addresses='' -c unix_socket_directories=$C" start > /dev/null \
    || { echo "$r START FAILED"; break; }
  echo "$r $("$PG/psql" -X -q -At -v ON_ERROR_STOP=1 -h "$C" -p 55432 -U postgres -d postgres \
    -c "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY" \
    -c "SELECT (SELECT count(*) FROM acct), (SELECT sum(bal) FROM acct), (SELECT count(*) FROM outbox), (SELECT coalesce(sum(amt), 0) FROM outbox), (SELECT sum(bal) FROM acct) + (SELECT coalesce(sum(amt), 0) FROM outbox) = 1001024000000000000" \
    -c "\copy (SELECT encode(k, 'hex'), bal FROM acct) TO '$C/$r.bal' WITH (DELIMITER ' ')" \
    -c "\copy (SELECT encode(dst, 'hex'), sum(amt) FROM outbox GROUP BY dst) TO '$C/$r.pending' WITH (DELIMITER ' ')" \
    -c "COMMIT" || echo QUERY FAILED)"
  "$PG/pg_ctl" -D "$C/$r" -w stop -m fast > /dev/null || { echo "$r STOP FAILED"; break; }
  echo "$r $(python3 bench/outbox_reconcile.py "$d/acks" "$C/$r.bal" "$C/$r.pending" 1000000000000 2>&1)"
done >> "$C/result.txt"; cat "$C/result.txt"; (cd "$C" && sha256sum *.bal *.pending) > "$C/snapshots.sha256"
```
After each block, stop and report if a line says `FAILED`. Each run gives two lines: `RUN accounts|balances|queued count|queued sum|t or f` (one snapshot), then `RUN {json}`
from the per-account check. Stop and report if any line says `FAILED`, a run is missing, or a run's second line has no
`{`.

## 4. The originals are unchanged (Claude Code)
```bash
C=/srv/snc-data/dc1-b2-outbox-check; for d in /srv/snc-data/dc1-b2-outbox/run00[3456]-*; do
  r=$(basename "$d"); (cd "$d" && sha256sum --quiet -c "$C/$r.manifest") && echo "$r ORIGINAL UNCHANGED" || echo "$r ORIGINAL CHANGED"
done | tee "$C/unchanged.txt"
pgrep -a -x postgres | grep -v defunct || echo "no postgres left"
```

## 5. Push the result (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; C=/srv/snc-data/dc1-b2-outbox-check; B=r640-dc1-b2-outbox-check
OUT=bench/results/dc1-trackb/b2-r640-outbox-check
git fetch origin && git checkout -B "$B" origin/main && mkdir -p "$OUT" \
  && cp "$C"/result.txt "$C"/unchanged.txt "$C"/origins.txt "$C"/snapshots.sha256 "$C"/*.manifest "$C"/*.log "$OUT"/ && git add "$OUT" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
     commit -m "dc1 B2 outbox: forensic check of runs 3 to 6" && git push -u origin "$B" && echo "PUSHED"
git checkout main; git status --short
```
Report to cody the step-3 output, the step-4 lines and whether `PUSHED` was printed. Do not interpret them. Do not
delete anything under `/srv/snc-data`.
