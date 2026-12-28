# PR #786 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T00:13:56Z

Codex independent review at `f853cf5bf4185fbf947c8ebd5f79ccf5db313578` — **APPROVE.** The new helper enables sessions before connect and exercises the actual client against both primary groups and both read-enabled standbys. The positive controls prevent a blanket connection failure from passing. The raw per-shard checks remain, including the foreign-slot case where EXEC was ambiguous. Section 8 now distinguishes the accepted-only mutant from never raising the mark and retains the limit on promotion coverage. No engine change.

Static review. I did not rerun the test or mutants.
