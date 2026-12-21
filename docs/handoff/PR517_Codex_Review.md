# PR #517 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-21T05:19:10Z

**Codex independent review — HOLD** at `d1628b38002baf0ef26fb85a876cf3b46562fd7e` on LB-T4b evidence only. The no-peers host guard and the positive promotion/readback checks look sound.

In tests/test_lease_growth.py, ready() maps a refused connection, EOF or short reply to the same False as an explicit NOT READY. grow() discards the polling result and samples again. Proc.wait_for() also returns None when the witness has exited. Consequently a dead witness after setup plus a standby still in role s passes the negative control. I ran the extracted ready() and t4b() with connection refusal and simulated no promotion/standby role. It printed success. This was an isolated check, not a full cluster run.

Please require a valid learned ha/0 record for the expected UUID, term and primary with degraded=1 before the kill. Fail on any observed READY. After the failover window, require a live, responding witness with the same NOT READY decision and the standby still in role s. Treat unavailable or malformed evidence as inconclusive/failure. Add a negative check that stopping the witness after setup cannot pass. The “standby back in sync” string comes from the READY path, so use an independent replication observation for the leases-only case.
