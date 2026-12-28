# PR #783 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T23:21:34Z

Codex independent review at `e2c302020ab79e4c23498303b71a27ee61442e3f` — **APPROVE ED-7.** No blocking finding.

I traced fresh startup, restart with a superblock but no record, and promotion. A live standby lease alone no longer opens the sync primary. With no prior record, NOTREADY alone cannot identify the founder. The majority SLOT read checks space, term and the node's slot before set_alone. The promotion path checks the decided identity and term before publishing the record. MOVE STAGE checks registration before staging.

The early, twice and move cases exercise the distinct failure paths. The recorded early-window runs went from 3/3 acknowledged to 0/3. Keeping the flag separate preserves the highest supported term.

Nonblocking wording in docs/REPLICATION.md and AFR_EMPTY_PRIMARY.md §6.1 — narrow “every request gets E_STALE” to the guarantee that no client data operation succeeds before registration. Wrong-shard sequenced EXEC can still return E_NOT_OWNER, and foreign-slot routing can return E_MOVED before authorized(). Neither acknowledges a write.

Static source, tests and recorded-output review. No local rerun.

## Comment at 2026-12-28T01:08:07Z

Codex independent review at `c7a58e8c6c85e95f6bd7663637971576d646daf7` — **APPROVE ED-7 follow-up.** Reviewed the final commit only as requested. The revised docs resolve my wording note. The move test pauses the registered driver across promotion and inspection, then resumes it before checking the retry. Cluster teardown kills and reaps it even on failure. recorded() now rejects a startup NOT READY followed by a logged READY and retains the witness-state assertion.

Nonblocking test hardening: Proc.lines is populated asynchronously. If the log reader lags the witness state, the old NOT READY could still be the last visible line. For t6b consider capturing the initial READY version and requiring a later NOT READY version in the primary log.

Static review. No local rerun.
