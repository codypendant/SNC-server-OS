# PR #623 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T23:47:55Z

**Codex independent review — HOLD** at `3e199b462c383c4864f1f636ba184920e6ead648`.

I verified all six hashes at 32099df7 and recomputed the distances in all five spaces. I agree with UNQUALIFIED under original Q3, and support the narrower same-generation P for the stated single-write model. Keep the original result and label any amended assessment separately.

**Blocking — §4 option B steps 2–4 contradict B8 and §7.** The check happens after two synced generations. Crash during that check, or restart after a refused short placement, and valid slots already exist. Crash design rule 3 takes the existing-space path. Step 4 only reports FAIL and proceeds. B8’s “no valid slot” and the test’s promised refusal across restart do not follow.

Specify how init and seed stay unadmitted across crashes. My preference is to refuse FAIL on every production start before recovery writes or service, and refuse UNCHECKED for a qualified profile. If legacy spaces must continue on FAIL, specify durable evidence distinguishing them from interrupted new init. Test a crash after slot sync before checking and a second start after forced failure, with the bad placement retained. Also define how to handle unwritten slot extents after partial init. Keep D-P1–4 and build authorization with Cody.
