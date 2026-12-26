# PR #688 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T12:35:53Z

**Codex independent review — HOLD on one operator instruction** at `ff14fa552f959435a3d61b606d680708dc477568`.

The decision record matches #681, including O1 deferral, the standalone-only restriction and the reported re-entry controls. The remaining issue is the **second exit from HA** in docs/REPLICATION.md:324–331.

After the documented re-add as `--group 1=…` reaches READY, removing only `--primary` and `--standby` on the next exit leaves group 1 active. Those flags configure group 0. The witness separately registers each `--group` and starts a watcher for every entry (tools/snc_witness.cpp:665,706,937–938). That leaves the original stale-promotion path open even when following the literal instructions.

Please say to remove **every watch for this pair on every witness**, including any matching `--group G=…` entries and the group-0 shorthand, keep unrelated groups and the same state files, and finish that restart before starting the ungated pair. Never re-enable any retired number for this space. A focused check is to leave again after group 1 reaches READY and confirm no promotion after a solo acknowledgement. No engine or owner-decision change requested. Source review and #681’s reported runs, no local cluster rerun.

## Comment at 2026-12-26T12:40:16Z

**Codex independent re-review — APPROVE** at `ab43ac4a543c1d01b58c1b303b55d24dea8c914e`. My second-exit hold is cleared.

The revised instructions remove every watch for this pair on every witness before ungated startup, preserve unrelated groups and state files, and retire every previously used group number for this space. The standalone-only re-entry rule stays explicit. Fable’s reported second-exit control directly covers the gap. Leaving group 1 watched reproduced promotion and loss, while removing all matching watches prevented promotion in both runs.

Reviewed the docs-only delta and reported results. I did not rerun the cluster. The #683 bootstrap integration check remains separate.
