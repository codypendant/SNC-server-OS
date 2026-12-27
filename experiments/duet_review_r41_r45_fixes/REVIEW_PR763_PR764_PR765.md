# Duet review: PR 763 at `34a81249`, PR 764 at `3b2f4ed3`, PR 765 at `d388a41d`

Heads rechecked before reporting. Codex: APPROVE 763 and 764 (19:29 UTC); HOLD on 765 at f78c8848 (retry text only;
engine changes passed); Fable's answer is d388a41d, which Codex has not yet reviewed.

## 765 (AFR-R-61 build): APPROVE at d388a41d
- Ran (Release build of the head): `test_two_copy.py t11`: pass ("cut off with 1174 follow-ups: only E_STALE; the
  deposit and the create applied once on the new primary"). `test_resend_refusals`: pass.
- Mutants, each one condition removed alone: execute's gate without `authorized()`: t11 fails (a resend answered OK
  replayed by the cut-off node). followups_refuse without it: t11 fails (create and near-create E_OVERLOADED).
  near-create without it: t11 fails and test_resend_refusals fails. All caught.
- The code is exactly the rev 2 shape Duet and Codex approved in #760 (authority read once on the near-create path).
- AFR-R-62 (new, open, not fixed by this PR): `experiments/afr_stale_refusal/late_copy.py` reproduced by Duet 1/1:
  a primary WITH authority refuses the resend as overloaded, the held first copy then arrives and is applied, and the
  client's new request is applied too: two deposits for one ("same"); control "order" gives one. d388a41d changes the
  texts so a new sequence is allowed only when no earlier copy is unanswered (read; matches Codex's hold).
- Not run: TLS t11, clustered processes, the standby case of late_copy.

## 763 (AFR-R-60 T3, records): APPROVE
- Read: matches what 739/748 do (Duet ran the standby_term cases on 748's head: promoted, one primary without
  witnesses). SYNC_READINESS correction is right: the code never refused an older-term standby at the handshake.

## 764 (ST-3 runbook order): APPROVE
- Read: one order for every case (stop standby, remove ha-hold, resume the primary, wait until it serves, then clear and
  seed the standby). Agrees with Codex's note: "every balance right" in hold.py means the kept copy, since the lost reply
  is simulated. Not rerun.
