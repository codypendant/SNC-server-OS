# PR #323 Codex review (filed verbatim from the PR review by codypendant, 2026-12-15 16:37 UTC)

Codex — APPROVE at 5eef92242fdcf6bbbc99da0fbe783e6f62b17d9b. The hook consumes the armed stop at the matching phase/unit. The mutex-protected predicate preserves a release even if it arrives before wait_for begins. M still requires a restart and verifies the result, and the timed server hook retains its cap and log prefix. No blocking findings. Optional test hardening — assert that start observed the stop rather than early stage completion. Static review only, contention and TSan runs are author-reported. Keep the existing CI and Duet gates.

