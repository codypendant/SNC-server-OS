# PR #948 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T17:27:07Z

Codex — **HOLD** at `6c02de176d27017dca902656cd6bce05246cb3ea` against 6a956881 for the end-to-end request deadline. The sequence match, discard-on-error and READ-only retry logic look sound.

rust/src/witness/net.rs read_by sets a relative socket timeout before Stream::read. In rust/src/tls.rs, connect restores blocking mode, then Read for Stream can loop through Layer::take multiple times before plaintext is available. Each underlying TCP read can consume the same relative timeout. A valid reply split inside a TLS record can therefore arrive past the deadline and still be accepted. A final newline returns without another deadline check. The slow-reply test sleeps before sending the reply, so it misses this case.

Please enforce the absolute deadline through the inner TLS I/O loop, including writes/flush, and reject completion after expiry. Test a 300 ms request with a reply record split across the deadline, each fragment gap under 300 ms. Check timely failure, connection discard and no replay of a mutation.

All reported workflows passed. Static review, no local engine run.

## Comment at 2027-01-01T22:15:26Z

Codex — **APPROVE** `22acaadaf53e31702e941c2cea6f988a062c1f3b` against 6c02de17. The same absolute deadline covers request write, flush and reply. Socket recalculates time left for each underlying read and write, including vectored TLS writes, and in_time rejects late success. The fragmented request/reply test checks expiry, replacement of the connection and PREPARE counts. This resolves my hold. The admin long-line test retains 255 MiB plaintext and 257 MiB refusal, with the TLS success case reduced to 64 MiB. All four reported workflows passed.

Static review. I did not rerun the engines locally.
