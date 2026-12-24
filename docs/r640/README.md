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
- **Root.** Owner decision, cody, 2026-12-06 02:45 UTC: "I don't care about full root. That box is that Linux OS is
  installed just for these tests. It's throwaway. It's going to be destroyed as soon as we're done with these tests."
  So on this lab host only, the R640 Claude runs a card's root step itself with `sudo -n` (the passwordless rule cody
  set up for user `solo`), and a card is one paste for cody. Root work stays in `bench/root_prep.sh`, called as the
  card writes it. The rule itself has not been checked from outside the host: a card that uses it records
  `sudo -n -l` and `ls -l bench/root_prep.sh` with its evidence. The script is in a checkout the R640 Claude can write,
  so the rule amounts to full root, which is what cody's decision accepts. Before that decision cards had cody paste the root line into his own SSH terminal; the B2 outbox
  session's root step was run by the R640 Claude ahead of it (recorded in `B2_OUTBOX_RESULT.md`). This rule ends with
  this install; a new host goes back to the password rule until cody decides otherwise.
- **Raw evidence.** Ack logs, data directories and exports stay on the R640 under `/srv/snc-data`; branches carry
  their sha256 manifests, not the raw files. cody keeps the install until all testing is finished (2026-12-06). Before
  the host is retired, one end-of-campaign step archives the raw inputs outside the repository with their sha256 and
  provenance, accessible for independent checks (Codex, PR 240 and PR 242 reviews), and the `r640-*` branches are
  kept.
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
- **Superblock placement** (owner decision, `docs/handoff/D02_SB_Placement_Owner_Decision.md`, D-P3). A qualified
  run's SNC data directory is never on tmpfs, and the run never passes `--sb-placement unchecked`. Every node's log
  must show `snc: superblock placement PASS`. A log that shows "no device-placement evidence" (tmpfs) or `UNCHECKED`
  makes the run unqualified.
- **Known gap.** TB-1 did not set the governor or `numa_balancing`, so its host state is unknown (UNRESOLVED). TB-S1
  set them but did not keep the output. Both are diagnostic or screening runs; no counted run may start without
  `host.txt`.
