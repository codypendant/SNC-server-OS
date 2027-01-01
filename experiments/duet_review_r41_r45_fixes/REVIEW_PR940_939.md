# Duet reviews, 2027-01-01 ~06:56 UTC (READ)
#940 at f9a1dc64 (test only): APPROVE. Against main it changes tests/test_baseline_retry.py, 3 lines: the standby is
stopped 0.9 s of each second instead of 0.7, so catch-up is still under way; the two-cancel check stays. Codex approves
(06:50:29), CI green.
#939 at 04c2bf52 (Rust Stage 5 slice A, cluster map): HOLD, with Codex (06:51:32).
READ plane.rs ~156: `if p.epoch > kept && keep(...).is_ok() { kept = ... }` then `self.adopt(&p)` runs whether or not
the map was written, so a node can serve under a map it failed to keep and, after a restart with control silent, fall
back to the older kept map. Adopt only what was kept. READ plane.rs `read`: any read error returns "" (absent), not only
NotFound, as Codex says. Codex's point 2 (a second start writing placement before it holds the directory lock) and
point 3 (D-30 self-redirect) not checked by Duet.
D-30 YES (correct the C++ spin, separately). D-31 YES (strict hex in the map).
