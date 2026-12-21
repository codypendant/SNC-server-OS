# Duet review: PR #521 (HOST:PORT refused at parse: empty host or bad port; t4b_dead tightened) at 393f7e4e
Base 3d1604f7 (#517 merged; differs from the 6cb044f9 we approved only in docs/handoff). Head confirmed via the API
before writing. Codex: APPROVE at 393f7e4e (12:22:37 UTC).

## Run here (RelWithDebInfo)
- Every caller of ha::parse_hostport / control::parse_members takes command-line input only (grep: snc_server,
  snc_witness, snc_ctl, control.h, snc_bench, snc_load, tests). No stored or wire data goes through the stricter
  parser, so no existing state can stop parsing. CONFIRMED by grep.
- snc_server --leases with ":7499", "h:65536", "h:-1", "h:80x", "h: 80", "h:00000", "h:000080", "a@:7499": exit 2 at
  parse, at once. "h:080" parses as port 80 (leading zero accepted). Unresolvable hosts (" :7499", "[::1]:80",
  "nosuchhost.invalid:7499") exit 2 at once on the existing resolve check, not after a wait.
- snc_witness --peers ":7499" and "h:65536": exit 2, no state file. snc_ctl --control the same: exit 2.
  `--rejoin 70000,...`: exit 2 (it wrapped before).
- Tests: test_startup_errors, test_witness, test_listen_exposure, test_snc_bench_cli, test_refound_state,
  test_lease_blocks, test_control, test_ckpt_cli pass; test_lease_growth t4b and t4b_dead pass.
- Breaks, each caught by test_startup_errors E7: empty host allowed; no upper bound on the port; non-digits allowed;
  --rejoin standby port back to atoi.
- t4b_dead (our and Codex's note on #517): now fails on any setup failure and asserts the stopped witness gave no
  answer. Read and run.

## Notes (not blocking)
- A trailing comma in a member list ("h:7499,") is tolerated (getline drops the empty field). Harmless.
- snc_ctl.cpp:177 keeps a now-redundant `port > 65535`.

**Verdict at 393f7e4e: APPROVE.**

## Merge check (2026-12-21 17:20 UTC)
#521 merged 16:21 UTC as da07092a from 393f7e4e, the head both reviewers approved. da07092a differs from 393f7e4e
only in docs/handoff (Codex review file, review queue). No new head, comments or reviews since our verdict.
No open SNC PR is newer than #521.
