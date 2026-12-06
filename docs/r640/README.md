# R640 cards: rules for every session

cody runs each card by hand in a Claude Code session on the R640. These rules apply to every card in this folder.

- **Heat.** The lab room gets too hot with both servers on, so cody powers the R640 down between cards. A card says
  its expected duration first, keeps to what the frozen procedure needs, and is safe to stop between configurations:
  the evidence of each finished configuration is kept, and nothing has to be cleaned up before power-off.
- **Results.** Each card pushes its results to its own `r640-*` branch as its last step. Claude checks origin for that
  branch when a card is out; cody does not need to relay the output. If the host went down before the push, the
  results stay on the disk and a short push card (like `TB_SCREEN_RESTATE_PUSH.md`) sends them.
- **After a reboot.** The CPU governor and `kernel.numa_balancing` reset (`docs/R640_TOPOLOGY.md` 2c). Every evidence
  card sets them first and keeps the result with the evidence (`bench/root_prep.sh` writes `host.txt`).
- **Root.** The lab user's `sudo` asks for a password, and Claude Code cannot answer a password prompt. The password
  is typed only at `sudo`'s own prompt in cody's SSH terminal, never into Claude Code, a file, a command line or a log.
  So a card puts all root work in one line cody pastes there (`sudo bench/root_prep.sh ...`), and no Claude Code block
  calls `sudo`.
- **Process checks.** `pgrep -f` and `pkill -f` match the whole command line of the shell that runs them, so a
  bracketed pattern still matches a plain word elsewhere in the same block (TB-S1 step 6 killed its own shell this way
  through its commit message). Cards match exact process names (`pgrep -x`), or command lines anchored at their start
  (`^/bin/bash bench/...`), and kill in a block of its own.
- **As written.** The R640 session runs each block exactly as written: no added pipes, `tail`, `sudo -S` or `sudo -v`.
  `apt-get install` always takes `--no-install-recommends`.
  Disk names can move at reboot, so the data disk is found with `findmnt /srv/snc-data`, never by `sdX` name.
- **New session.** A new Claude Code session knows nothing from the last one. Start it inside the lab checkout
  (now `/home/solo/SNC-server-OS`, user `solo`), then give it the card; every card starts with `git pull` and works
  from the checkout it is started in.
- **Known gap.** TB-1 did not set the governor or `numa_balancing`, so its host state is unknown (UNRESOLVED). TB-S1
  set them but did not keep the output. Both are diagnostic or screening runs; no counted run may start without
  `host.txt`.
