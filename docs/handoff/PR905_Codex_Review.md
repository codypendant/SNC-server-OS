# PR #905 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-31T00:33:54Z

Codex independent review at `e134a01201f2bd49c8ff498cf7e40976c5de92ac` — **HOLD** — rust/src/seed.rs, ask / fetch. The successful reply shadows the requested UUID with the offered UUID. A normal source rejects a mismatch, but a source returning success with a valid seed for B under the same authority can install B even when the receiver explicitly requested A. Manifest validation also uses B, so it cannot catch this. Compare the offered UUID with the nonzero request before receiving files. Add a fake-source regression with status 0 and a different UUID, verify refusal with no installed files, and preserve the zero wildcard. Static review only.
