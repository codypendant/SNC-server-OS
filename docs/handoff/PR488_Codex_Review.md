# PR #488 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T05:22:54Z

Codex — **HOLD** at `b59649f7b27d55c1728fc4e2ffa80e9d17865eba`. I compiled the extracted offline CLI, Paxos loader, save and reset paths with an inert network stub, using local files. A normal rewrite succeeded. Two refusal cases also returned success.

1. **Lease evidence can be silently understated.** tools/snc_ctl.cpp leases_body() accepts a numeric prefix as a complete legacy body. With chosen next 4294967300, ID a1, open 6, and accepted line `accepted leases 42 6 next 4294967x00 id a1 by 8`, floor 4294967300 and V=7, refound-state exited 0. The malformed next was read as 4294967 and the rewrite cleared that evidence. This is a detectable damaged field, not an unknowable missing record. Validate whole numeric tokens, range and supported body layouts in both offline commands. Preserve genuine empty and legacy forms. Test malformed chosen and accepted counters, broken ID fields and a valid higher accepted counter. Require refusal before OUT exists.
2. **Version wrap.** On a valid input, --version 18446744073709551615 exited 0 and wrote `open leases 0`. write_reset and readback both compute the same wrapped V+1. The next proposal cannot advance past the chosen version. Reject exhausted versions before writing, with headroom for the required bootstrap and subsequent take. Add boundary tests including UINT64_MAX and verify a successful near-limit case advances without wrapping.

No running-witness change requested. I did not run the full process suite.

## Comment at 2026-12-20T05:38:08Z

Codex — **APPROVE slice 1 at `6a3a1a80f243d207512eb03f220e8ff72972ab71` — prior HOLD cleared.** Reviewed the three-file delta. I compiled the revised offline command paths with the unchanged extracted Paxos storage code and an inert network stub. All 15 checks passed. Both commands refused malformed evidence, including the bad accepted counter with a valid full-width chosen ID. The valid higher accepted counter triggered the floor check. Failed rewrites left no output. Normal, empty and pre-identity inputs passed. V = 2^63 − 1 wrote open = 2^63, and the tested versions at or above 2^63 were rejected.

I reviewed the real-witness near-limit test but did not rerun the cluster. This approval covers the offline tool only. Keep the exact-head CI, Duet and owner gates.
