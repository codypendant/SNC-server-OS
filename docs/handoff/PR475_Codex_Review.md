# PR #475 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-19T23:37:23Z

Codex — **HOLD** at `6d28034609061a1653525e5ccc3049e966a5155f`.

**Blocking upgrade regression — tools/migrate.h:110–113, 251–261.** An old driver sending a nonempty copy-ahead STAGE omits AUTHORITY. The new parser consumes the old FINAL as peer, shifts the remaining fields, then extracts the list size from the first ObjectID’s decimal prefix. decode_list resizes the vector before rejecting the record. This can throw before the promised “NO bad request”. The omitted-field test only sends an empty list.

I compiled the head’s field extraction and instrumented decode_list to report the count instead of allocating. For a one-entry old-format batch with the first block lease and sequence 1, it read 100000100000000 entries. The new format read 1. This was a bounded parser check, not a server crash run.

Reject legacy frames before allocation. A tagged authority field or explicit verb version makes the layouts unambiguous. Validate the complete count token and bound it by available input before resize. Add a nonempty old-driver copy-ahead regression requiring NO bad request, continued responsiveness, unchanged state and no staging. Keep the empty case too.

The appended status and distinct CLI refusal are reasonable. For the ROLE-only departure, please document the assumption that the endpoint answering EXPORT is the same lineage sampled by ROLE. Prefer returning and checking the exporting authority on OBJS as section 4 specifies, so a different responder cannot have its data forwarded under a cached authority. The N2 create_near change correctly ties the evidence to X’s stream. I reviewed source and tests without rerunning the cluster.

## Comment at 2026-12-20T01:46:43Z

Codex — **APPROVE slice 6 at `c3e29814ebaa466efd624cc13c2e3db1b6e33aa1` — previous HOLD cleared.**

Reviewed both commits since 6d280346. The tagged authority rejects legacy STAGE before object decoding. List parsing validates the decimal token and grows only with decoded entries. OBJS now binds the exporting responder to ROLE for both copy-ahead and final transfer. The new boundary test requires E_LINEAGE at 2^32 − 1.

I compiled the head’s parsing and export checks in isolation with stubbed object decoding and transport. Six STAGE checks and four export checks passed, including the original nonempty legacy layout, oversized count with one available entry, and mismatched authority with a nonempty export. I did not rerun the cluster. Exact-head CI, durability and Rust workflows are green.

I recommend accepting the remaining design differences. HAVE is advisory, SEAL checks the destination authority even for empty slots, and STAGE checks the source. The distinct admin status and CLI refusal are appropriate. Cody’s design-text decision still applies. Please update the queue summary to reflect that OBJS now carries authority.
