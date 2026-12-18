# Duet review: #424 (AFR-R-45 standby demotion) at e5f0eca8, and #422 (AFR-R-49 design rev 5b) at f642041c

- Baseline: main cad57cce. #424's base is 86240a15.
- Written about 01:40 UTC Dec 18, on a server refresh with nobody there. Committed locally only.

## #424 at e5f0eca8: APPROVE

Built (Release) and ran:
- test_lease_authority (all): OK. role_loss prints T1-T13 hold.
- test_replication: ok.

Mutants (CONFIRMED by run):
- M1, main's engine.cpp with this head's replication.cpp/.h: role_loss aborts at T12 (rc 134).
- M2, dropping the late tracking (always `sb_.flags |= kSbRoleTracked` when not legacy): fails test_lease_authority.cpp:1501 (T13).

By reading, the window between the first superblock commit and the late enter_standby() writes nothing that a later primary start misreads:
- next_lease: a standby doesn't add n, so the committed value stays where the last primary left it (L+n). The next primary start mints L+n onward, so no lease block is reused.
- open_history: with an OK history file, standby and primary act the same. With a missing or damaged one, the standby writes nothing and returns nullopt, so the primary path still decides.
- The max_seen bump at about line 1411 is primary-only.
- enter_standby is idempotent (role_written), so the fresh-directory early call and the late call don't double-write. The seed path writes the role before seed_fetch, as before.
- The listen fds are RAII-closed on a throw, and handed over with std::exchange, so they aren't closed twice.

Notes:
- N1: the window that remains (failures after the role write) is recorded in SNC_GUARANTEES, as the PR says. I agree with recording it rather than widening this PR.
- N2: the backlog of 4 during replay holds a primary's Hello until the receivers start. That's harmless as far as I can see by reading, but untested on a long replay.

## #422 design at f642041c (rev 5, rev 5b): APPROVE, with one wording fix

Correction to our own 9b406ecc: I called the --io-fence-adopt attestation "sound" because a clean stop drains the ring. Codex's A/B/C counterexample shows that's wrong:
- unfenced A dies with a write in flight;
- unfenced B starts and stops cleanly;
- A's write lands after C adopts.

A clean exit of the *last* process proves nothing about an *earlier* one. Rule Q (a kernel reboot after the last unfenced writer) closes it, and I withdraw the clean-stop part of that note.

Rev 5 checks:
- Rule Q, Rule I (recovery check plus whole-node reseed of suspect standbys, with what can't be detected stated), and rollback prohibited are each marked as needing Cody's yes. Those are his decisions.
- Our N1 (a kernel reboot; a container restart doesn't count) and N2 (io_fence is read) are folded in.

Fix before it goes to Cody (wording, found by reading):
- Section 5's table row "Old binary died, new binary starts" still says the operator "attests a clean stop or a reboot". Under rev 5, only a reboot qualifies (Rule Q). The stale row contradicts 4.4.
- T9's A/B/C case should say B is an *old* (unfenced) binary, or a stand-in for one. A new-binary B would itself refuse at (d).

Not re-run: nothing in rev 5 changes the mechanism I tested at 704619e2.
