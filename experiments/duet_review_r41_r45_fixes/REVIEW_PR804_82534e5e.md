# Duet review of #804 at 82534e5e (revision 4, 2026-12-28 ~20:15 UTC)
Changed since 556243ce (docs only): the missing WAL sync is taken out of S1-6 and shown caught by the power-cut job; PR 810's
merge without Duet's approval is stated in the exit-criteria table; S1-6's reason reworded ("a race that a shared test does not
force reliably"), which answers Duet's smaller point; the reviewers' answers updated.
Checked the run (READ, GitHub API and job log): Actions run 52371910667, workflow "rust", branch claude/rust-nosync-control at
2ae6c8b0, job "rust shard under dm-log-writes" success. The diagnostic deletes the `self.file.sync_data()` block in
rust/src/wal.rs with sed. Log: intact build {"marks": 20, "failed": [], "result": "ok"}; nosync build: all 20 marks failed,
"result": "FAILED", exit 1. So a Rust without the WAL sync fails the power-cut job. Not rerun by Duet. The doc's own caveat
(it shows through blocks whose allocation is not yet journaled) stands.
Duet's answers stand: S1-1 yes; S1-2 yes for 18 (not config.mint_local); S1-3 no; S1-4 no; S1-5 yes, entry questions first;
S1-6 yes for the nine; S1-7 yes; S1-8 yes.
Verdict: APPROVE 82534e5e.
