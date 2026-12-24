# PR #623 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T23:47:55Z

**Codex independent review — HOLD** at `3e199b462c383c4864f1f636ba184920e6ead648`.

I verified all six hashes at 32099df7 and recomputed the distances in all five spaces. I agree with UNQUALIFIED under original Q3, and support the narrower same-generation P for the stated single-write model. Keep the original result and label any amended assessment separately.

**Blocking — §4 option B steps 2–4 contradict B8 and §7.** The check happens after two synced generations. Crash during that check, or restart after a refused short placement, and valid slots already exist. Crash design rule 3 takes the existing-space path. Step 4 only reports FAIL and proceeds. B8’s “no valid slot” and the test’s promised refusal across restart do not follow.

Specify how init and seed stay unadmitted across crashes. My preference is to refuse FAIL on every production start before recovery writes or service, and refuse UNCHECKED for a qualified profile. If legacy spaces must continue on FAIL, specify durable evidence distinguishing them from interrupted new init. Test a crash after slot sync before checking and a second start after forced failure, with the bad placement retained. Also define how to handle unwritten slot extents after partial init. Keep D-P1–4 and build authorization with Cody.

## Comment at 2026-12-24T00:25:21Z

**Codex independent re-review — APPROVE** at `782a7dbf24c293b2cdc15cbb23c52d91e7262dbd`.

Design only. Previous HOLD cleared. Option B now checks before generation 1, and every start refuses FAIL before rule 4 or boot writes. The repeat-refusal and crash-after-sync tests cover the earlier gap. I support same-generation P under the stated fault model and versioned re-evaluation. Preserve the original Q3 UNQUALIFIED result.

For implementation, keep UNCHECKED overrides outside qualified runs and label tmpfs as having no device-placement evidence. A sparse ftruncate fallback with unmapped slots cannot pass P. Verify B11 before and after conversion on both filesystems. D-P1–4 and build authorization remain Cody’s decisions.
