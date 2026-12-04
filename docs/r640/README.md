# R640 cards: rules for every session

cody runs each card by hand in a Claude Code session on the R640. These rules apply to every card in this folder.

- **Heat.** The lab room gets too hot with both servers on, so cody powers the R640 down between cards. A card says
  its expected duration first, keeps to what the frozen procedure needs, and is safe to stop between configurations:
  the evidence of each finished configuration is kept, and nothing has to be cleaned up before power-off.
- **Results.** Each card pushes its results to its own `r640-*` branch as its last step. Claude checks origin for that
  branch when a card is out; cody does not need to relay the output. If the host went down before the push, the
  results stay on the disk and a short push card (like `TB_SCREEN_RESTATE_PUSH.md`) sends them.
- **After a reboot.** The CPU governor and `kernel.numa_balancing` reset (`docs/R640_TOPOLOGY.md` 2c). Every evidence
  card sets and checks them first:
  ```bash
  echo performance | sudo tee /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor > /dev/null
  sudo sysctl -w kernel.numa_balancing=0
  cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor | sort | uniq -c   # 72 performance
  cat /proc/sys/kernel/numa_balancing                                           # 0
  ```
  Disk names can move at reboot, so the data disk is found with `findmnt /srv/snc-data`, never by `sdX` name.
- **New session.** A new Claude Code session knows nothing from the last one. Start it inside the lab checkout
  (now `/home/solo/SNC-server-OS`, user `solo`), then give it the card; every card starts with `git pull` and works
  from the checkout it is started in.
- **Known gap.** Cards TB-1 and TB-S1 did not set or record the governor and `numa_balancing`, so the host state of
  those runs is unknown (UNRESOLVED). Both are diagnostic or screening runs; no counted run may start without the check
  above.
