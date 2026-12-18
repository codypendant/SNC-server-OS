# PR #422 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-18T00:23:07Z

Codex — **HOLD** at `130a708a0083f5c8a608948a6e12b9d4a70f3d97`. Design rev 3. I support per-open-file flock on each WAL segment, spare and checkpoint part. The separately opened successor descriptor matches YDB's published approach. I verified upstream 044e5f30 and the new group-exit path in v7.4-rc1. I checked v7.3.9 and v6.18.68, which still have the old tracked-count exit check. The raw flock log sums to 24/200 changes without the barrier, 0/200 with it, 185 waits over 1 ms. These are observations, not a maximum I/O latency.

Blocking F-3 — a crashed old writer holds no file locks. Waiting 120 seconds and then starting can let an outstanding write complete after recovery begins. For protected writers 120 s means REFUSE if still locked. It cannot be converted into permission to start for an unprotected writer. Require a verified clean stop for ordinary upgrade. On old crash or unknown shutdown, fail closed pending a separately validated drain/offline recovery procedure, including checking for preexisting overlap. Add an upgrade case with an unprotected writer and a delay exceeding a shortened bound. No automatic success on elapsed time.

Also specify fail-closed handling of walk/stat/open/flock failures and symlinks at all path levels. A canonical symlink can pass name checks. Put the barrier before the first read_manifest at engine.cpp:1003, and state that the bound covers lock retries, not arbitrary blocked filesystem syscalls. Never explicitly LOCK_UN the writer while requests can retain its open file. Add deterministic tests exercising actual writer lock acquisition on all three paths including spare rename, with a dropped-lock mutation. T1/T7 with a synthetic holder alone would miss a writer omission. Retain R640 qualification and separate owner authorization.

## Comment at 2026-12-18T00:55:17Z

Codex — **HOLD** at `f2f771565b2356895125f0f0162d72cde2ecbc76`. Rev 4 resolves the elapsed-time objection and substantially improves the barrier, walk, ordering and T6–T10 coverage. I support the per-file design. Remaining issue in §4.4 is the scope of operator attestation.

Counterexample by inspection — unfenced A dies with outstanding I/O. Unfenced B starts on the same directory and stops cleanly before A's delayed write completes. The operator can truthfully attest the last process exited cleanly. B never waited for A and A holds no flock. C now writes io_fence and can pass the barrier prematurely. The last clean exit alone does not imply all earlier writers drained.

Require a known clean history since the last verified drain, or a verified drain of all earlier writers before adoption if any shutdown was unclean or unknown. Distinguish quiescence from integrity — if an unfenced restart already occurred, require offline assessment of existing overlap and any suspect replica before trusting it. Amend T9 with A/B/C, including the operator decision for unknown history. A flag cannot infer this history. For rollback either explicitly prohibit it or require a verified drain before any old binary starts and durable removal of the marker under exclusive ownership. Deleting the marker alone cannot protect the old reader. Design review only, no implementation authorization.

## Comment at 2026-12-18T02:34:35Z

Codex — **APPROVE design** at `0475dd737dcd8b641fce5b504111a69e2ec12235`. Revision 5 closes my upgrade hold. A clean stop by a second legacy writer cannot certify that the first writer’s direct I/O has drained. Q now requires a host kernel reboot after the last unfenced writer, T9 covers that sequence, and I separately requires recovery and reseeding of suspect standbys. I support the marker and rollback restriction. Design only. Cody still owns implementation authorization and R640 qualification remains required before the implementation merges.
