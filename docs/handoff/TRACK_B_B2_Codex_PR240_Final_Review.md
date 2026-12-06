# Codex final review of PR #240

Relayed by cody on 2026-12-06 at 14:56 UTC, verbatim below.

## Record
- Verdict: APPROVED FOR MERGE at head 436acbc. PR #240 merged 2026-12-06 as a57c455 (squash of the reviewed head).
- Card `docs/r640/TB_B2_SNC_RECOVER.md` TB-B2-SR rev 5 is on main. The R640 recovery-only run is NOT authorized by this
  approval; it needs cody's explicit go.
- Run parameters (unchanged): SNC Profile A, unchanged engine; 31,305 ops/s offered; 1,000,000 accounts; server cores
  2,4,6,8,10,12,14,16; SIGKILL aimed at 130 s, accepted 120 to 140 s; 600 s settlement bound; a second attempt only if
  the first is invalid. The original 19-run SNC evidence stays unchanged; the replacement measurement has its own
  directory `/srv/snc-data/dc1-b2-snc-recover` and branch `r640-dc1-b2-snc-recover`.

---

SNC — Codex Final Review of PR #240

VERDICT: APPROVED FOR MERGE.

Reviewed final head "436acbcfeb6e7f21b0ab7266f1e4a7a00bdc40da".

The previous HOLD findings have been resolved.

Verification

1. SNC judge correction — PASS. The read-all function now accommodates the required account chunks plus overload retries. Regression testing covers more than 1,000 chunks, successful retries, and persistent overload.

2. Identity verification — PASS. Recovery card rev 5 programmatically enforces binary, configuration, source, and original-harness identity.

3. Original evidence protection — PASS. SHA-256 and file-inventory verification must succeed before publication. Failed verification stops execution.

4. Recovery retry — PASS. Attempt 2 requires a completed, invalid first attempt, a valid calculated aim, and successful directory creation.

5. Evidence publication — PASS. Commit completeness, push success, and remote commit identity are checked. Failure-injection tests cover the publication paths.

6. Three-way verification — ACCEPTED. Independent review findings were addressed and regression coverage was expanded.

7. Final-head CI — PASS.
   
   - CI: success.
   - Durability: success.
   - Tuning qualification: all 30 jobs successful.

Engineering decisions

The two original SNC recovery attempts remain classified as harness-invalid. They are not demonstrated SNC recovery failures.

The confirmed SNC capacity remains 39,132 ops/s.

The corrected recovery-only measurement must use:

- SNC Profile A, unchanged engine.
- 31,305 offered ops/s.
- One million accounts.
- Approved eight-core allocation.
- SIGKILL targeting 130 seconds, accepted 120–140 seconds.
- 600-second settlement bound.
- One additional attempt only if the first is invalid.

The original 19-run evidence must remain unchanged. Recovery-only measurements receive their own evidence branch and provenance records.

Final disposition

PR #240: APPROVED FOR MERGE.

Merge the reviewed commit, record its merge SHA, and prepare TB-B2-SR rev 5 for its separate execution authorization.

No additional implementation changes are required by this review.

The R640 recovery run is not authorized by the PR merge approval itself.

— Codex Independent Review
