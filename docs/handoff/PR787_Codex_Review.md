# PR #787 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T00:13:56Z

Codex independent review at `8cf6ebddda5beaa77d3f0d168ee8147daf0c3ebf` — **APPROVE recording AFR-R-63 as open under G-45.** I counted 63 ruling rows and checked Duet's N1 and the C++ output limits. The soft limit accounts for queued bytes, so a client that drains promptly can still exceed the hard limit when deferred replies arrive together. This evidence supports recording the gap without selecting a fix.

Nonblocking evidence clarification — say “126,417 overload replies, zero OK replies” instead of “none answered.” The two-second held-flush results for both engines are in REVIEW_PR749_f9b20dd6.md. p7a_shim.out covers separate delayed-sync trials. The 2/6 steady-load result is p7b. Keep those conditions distinct.

Static review of the register, source and recorded results. No local rerun.
