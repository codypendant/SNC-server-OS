# R640 card TB-S1-PUSH: push the finished TB-S1 results (about 2 minutes)

For a new Claude Code session on the R640, started inside the lab's checkout of codypendant/SNC-server-OS. TB-S1
(`docs/r640/TB_SCREEN_RESTATE.md`) finished, but its results branch `r640-dc1-screen-rs` is not on GitHub: the host
was powered down before step 6 ran or its push went through. This card only finds the results and pushes them. It
runs nothing else, starts no benchmark and deletes nothing. Run every block with the Bash tool. If a step fails, stop
and report the output.

## 1. Where things stand
```bash
cd "$(git rev-parse --show-toplevel)" && git fetch origin && git status --short && git branch --list 'r640-dc1-screen-rs'
OUT=bench/results/dc1-trackb/screen-r640-rs; ls "$OUT" | head -80; cat "$OUT/status.txt"
ls -l /srv/snc-data/dc1-screen-rs.run.log /srv/snc-data/dc1-screen-rs.blk.log /srv/snc-data/dc1-screen-rs.idle.txt
cat /srv/snc-data/dc1-screen-rs/report/status.txt; du -sh /srv/snc-data/dc1-screen-rs
pgrep -af '[r]estate-server|[r]esp_bench|^/bin/bash bench/[b]lk_sample|^/bin/bash bench/restate/[s]creen_run' || echo "nothing running"
```
Stop and report if `status.txt` has no `runner exit` line in either place (the run did not finish), or anything is
running.

## 2. Push
If step 1 listed the local branch `r640-dc1-screen-rs`, run only the first block; otherwise only the second.
```bash
cd "$(git rev-parse --show-toplevel)" && git checkout r640-dc1-screen-rs && git log --oneline -1 --stat | head -20 \
  && git push -u origin r640-dc1-screen-rs; git checkout main
```
```bash
cd "$(git rev-parse --show-toplevel)"; OUT=bench/results/dc1-trackb/screen-r640-rs
test -e "$OUT/status.txt" || cp /srv/snc-data/dc1-screen-rs/report/* "$OUT/" 2>/dev/null || { mkdir -p "$OUT" && cp /srv/snc-data/dc1-screen-rs/report/* "$OUT/"; }
cp /srv/snc-data/dc1-screen-rs.run.log "$OUT/run.log"; cp /srv/snc-data/dc1-screen-rs.blk.log "$OUT/blk.log"
cp /srv/snc-data/dc1-screen-rs.idle.txt "$OUT/blk-idle.txt"
git checkout -b r640-dc1-screen-rs && git add "$OUT" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
  commit -m "dc1 TB-S1: R640 Restate tuning screens RS-01..RS-12 with blktrace samples" \
  && git push -u origin r640-dc1-screen-rs
git checkout main
```
Report to cody: the step 1 output, which block ran, and whether the push worked. Do not delete
`/srv/snc-data/dc1-screen-rs` or `/srv/snc-data/dc1-tb1`. cody may power the host down after this card.
