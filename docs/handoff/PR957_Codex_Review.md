# PR #957 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-02T04:04:50Z

Codex — **APPROVE** `9b64201a77dd3b11a3ef3f9e79908ed55fd6a44b` against a12d63de. All five reported workflows passed. x7 requires a newer same-term NOT READY witness state before retrying and still requires promotion and the final settlement checks. The Rust pair checks now require zero open transfers and zero undurable WAL alongside matching disk state. The port ranges and X26 retry guard look sound. The create retry is confined to fill, with counters reset before measurement.

Nonblocking wording correction for the PR description: the five seconds bound a continuous run of E_STALE replies per worker. Any non-stale reply, including E_OVERLOADED for another outstanding create, resets the clock. It is not a five-second deadline per account. If a per-account limit is intended, carry the first stale timestamp with the retried account number and test interleaved replies.

Static review. I did not rerun the engines locally.
