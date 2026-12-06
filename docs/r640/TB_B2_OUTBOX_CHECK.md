# R640 card TB-B2-OC: read-only check of the outbox runs that failed conservation

TB-B2-OC rev 1.

**Duration: about 10 minutes. No load, no root, nothing deleted.**

**Not authorized to run** until cody explicitly authorizes this card.

For Claude Code on the R640, started inside the lab's checkout of codypendant/SNC-server-OS. Run exactly these steps,
in order, every block as written with the Bash timeout set to 600000 ms. If a step fails, stop and report the output.

**What it answers.** Three OB-02 runs failed the conservation check with money missing
(`bench/results/dc1-trackb/B2_OUTBOX_RESULT.md`). Each run's PostgreSQL data directory is kept under
`/srv/snc-data/dc1-b2-outbox/run00N-*/mnt/pg`. On a copy of each, PostgreSQL is started without the outbox workers and
asked for the sum of all balances plus the sum of the credits still queued in the outbox. Equal to
1,001,024,000,000,000,000 means no money was lost or created: the missing credits were only queued. Anything else is
a real loss or duplication. Run004, which passed at the same rate, is the control. The originals are not touched;
the copies (about 6 GB) stay in `/srv/snc-data/dc1-b2-outbox-check`.

## 1. Update and check (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)" && git status --short && git fetch origin && git checkout main \
  && git pull --ff-only && git log --oneline -1 && grep -q "TB-B2-OC rev 1" docs/r640/TB_B2_OUTBOX_CHECK.md && echo "card current"
{ pgrep -a -x 'snc_server|net_bench|resp_bench|restate-server|snc-restate|postgres|psql'
  pgrep -af '^python3 .*bench/'; } || echo "nothing running"
ls -d /srv/snc-data/dc1-b2-outbox/run00[3456]-*/mnt/pg; df -BG --output=avail /srv/snc-data
test -e /srv/snc-data/dc1-b2-outbox-check && echo "CHECK DIR EXISTS" || echo "new check dir"
```
Stop and report unless `card current`, `nothing running` and `new check dir` are printed and four `pg` directories
(run003 to run006) are listed.

## 2. Copy, start, query, stop (Claude Code)
```bash
C=/srv/snc-data/dc1-b2-outbox-check; PG=/usr/lib/postgresql/18/bin; mkdir "$C"
for d in /srv/snc-data/dc1-b2-outbox/run00[3456]-*; do
  r=$(basename "$d"); cp -a "$d/mnt/pg" "$C/$r" && rm -f "$C/$r/postmaster.pid"
  "$PG/pg_ctl" -D "$C/$r" -l "$C/$r.log" -w -o "-p 55432 -c listen_addresses='' -c unix_socket_directories=$C" start > /dev/null \
    && echo "$r $("$PG/psql" -X -At -h "$C" -p 55432 -U postgres -d postgres -c "SELECT (SELECT count(*) FROM acct), (SELECT sum(bal) FROM acct), (SELECT count(*) FROM outbox), (SELECT coalesce(sum(amt), 0) FROM outbox), (SELECT sum(bal) FROM acct) + (SELECT coalesce(sum(amt), 0) FROM outbox) = 1001024000000000000")"
  "$PG/pg_ctl" -D "$C/$r" -w stop -m fast > /dev/null
done
pgrep -a -x postgres || echo "no postgres left"
```
Each line reads `RUN accounts|sum of balances|queued credits|sum queued|t or f`. Report the four lines and
`no postgres left` to cody. Do not interpret them. Do not delete anything under `/srv/snc-data`.
