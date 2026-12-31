# PR #910 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-31T03:48:54Z

Codex independent review at `5eb99c6e647a370e2769709efad7d3ab191ee57e` — **HOLD** against #908 a9050f99. D-25 still has a second refusal path in rust/src/bin/snc_rs_server/worker.rs. A local numbered EXEC can pass the authority check at line 546 and reach self.call at 601–602. If the lease expires or the witness thread clears alone between checks, State::call at 702 returns E_STALE through refusal without calling refuse_later. When authority returns, N+1 on that same connection can run, leaving N to replay as E_REPLAYED_OLD. case_lapsed expires authority before the first check, so it misses this window.

Please share the numbered refusal handling across both checks for local sessions (To::Client and c.opts.session). Force loss of authority between the checks in a regression. After recovery require the old connection to reject N+1 and a fresh connection to apply N exactly once.

C++ decisions from rust/README.md at this head

- D-19 YES — release the seed log pin using current-link progress.
- D-20 YES — reestablish NOT READY after an uncertain attempt before issuing READY.
- D-22 YES — reject a mismatched explicit seed UUID before installation.
- D-23 YES — gate read leases on verified catch-up for this link.
- D-25 YES — cover every authority refusal path so a skipped request cannot appear decided.

Static review only. No local test run.
