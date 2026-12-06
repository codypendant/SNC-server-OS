# R640 card TB-B2-OC: read-only check of the outbox runs that failed conservation

TB-B2-OC rev 1.

**Duration: about 10 minutes. No load, no root, nothing under the original runs is changed or deleted.**

**Not authorized to run** until cody explicitly authorizes this card.

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS. Run exactly these steps,
in order, every block as written with the Bash timeout set to 600000 ms. If a step fails, stop and report the output.

**What it answers.** Three OB-02 runs failed the conservation check with money missing
(`bench/results/dc1-trackb/B2_OUTBOX_RESULT.md`). Each run's PostgreSQL data directory is kept under
`/srv/snc-data/dc1-b2-outbox/run00N-*/mnt/pg`. On a copy of each, PostgreSQL is started without the outbox workers and
asked for the sum of all balances plus the sum of the credits still queued in the outbox. Not equal to
1,001,024,000,000,000,000 means money was lost or created. Equal means no net loss: the missing credits were queued
(a loss and a duplication that cancel exactly are not excluded). Run004, at the same rate, passed the conservation
check (it failed on probe misses) and is the control. The copies (a few GB) stay in
`/srv/snc-data/dc1-b2-outbox-check`; the results go to branch `r640-dc1-b2-outbox-check`.

## 1. Update and check (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main \
  && git pull --ff-only && git log --oneline -1 && grep -q "TB-B2-OC rev 1" docs/r640/TB_B2_OUTBOX_CHECK.md && echo "card current"
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|psql'
  pgrep -af '^python3 .*bench/'; } || echo "nothing running"
ls -d /srv/snc-data/dc1-b2-outbox/run00[3456]-*/mnt/pg; df -BG --output=avail /srv/snc-data
test -e /srv/snc-data/dc1-b2-outbox-check && echo "CHECK DIR EXISTS" || echo "new check dir"
```
Stop and report if `git status` lists any change, unless `card current`, `nothing running` and `new check dir` are
printed, four `pg` directories (run003 to run006) are listed, and at least 20 GB is free.

## 2. Copy, start, query, stop (Claude Code)
```bash
C=/srv/snc-data/dc1-b2-outbox-check; PG=/usr/lib/postgresql/18/bin; mkdir "$C" && for d in /srv/snc-data/dc1-b2-outbox/run00[3456]-*; do
  r=$(basename "$d"); cp -a "$d/mnt/pg" "$C/$r" || { echo "$r COPY FAILED"; break; }
  "$PG/pg_ctl" -D "$C/$r" -l "$C/$r.log" -w -o "-p 55432 -c listen_addresses='' -c unix_socket_directories=$C" start > /dev/null \
    || { echo "$r START FAILED"; break; }
  echo "$r $("$PG/psql" -X -At -v ON_ERROR_STOP=1 -h "$C" -p 55432 -U postgres -d postgres -c "SELECT (SELECT count(*) FROM acct), (SELECT sum(bal) FROM acct), (SELECT count(*) FROM outbox), (SELECT coalesce(sum(amt), 0) FROM outbox), (SELECT sum(bal) FROM acct) + (SELECT coalesce(sum(amt), 0) FROM outbox) = 1001024000000000000" || echo QUERY FAILED)"
  "$PG/pg_ctl" -D "$C/$r" -w stop -m fast > /dev/null || { echo "$r STOP FAILED"; break; }
done > "$C/sums.txt"; cat "$C/sums.txt"
```
Each line must read `RUN accounts|sum of balances|queued credits|sum queued|t or f`, four lines, run003 to run006.
Stop and report if any line says `FAILED` or a line is missing.

## 3. Push the result (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; C=/srv/snc-data/dc1-b2-outbox-check; B=r640-dc1-b2-outbox-check
OUT=bench/results/dc1-trackb/b2-r640-outbox-check
git fetch origin && git checkout -B "$B" origin/main && mkdir -p "$OUT" && cp "$C"/sums.txt "$C"/*.log "$OUT"/ && git add "$OUT" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
     commit -m "dc1 B2 outbox: read-only conservation check of runs 3 to 6" && git push -u origin "$B" && echo "PUSHED"
git checkout main; git status --short
```
Report to cody the four lines and whether `PUSHED` was printed. Do not interpret them. Do not delete anything under
`/srv/snc-data`.
