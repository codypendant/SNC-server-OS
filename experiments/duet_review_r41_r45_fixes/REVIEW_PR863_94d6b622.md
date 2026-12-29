# Duet review of #863 at 94d6b622 (S2-12 check), 2026-12-29 ~18:00 UTC: APPROVE (READ)
C++ scan_part takes the manifest and refuses when stream >= start_lsn.size() or the part header's first_lsn differs from
the manifest's start_lsn; Rust Manifest::load compares the header start with start_lsn[s] (start_lsn and parts both have
n entries after decode, so no out-of-range index). Same words as other part mismatches. Matches Duet's S2-12 answer.
No Codex verdict at review time.
