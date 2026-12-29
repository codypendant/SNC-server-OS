# Duet review of #862 at b916d132 (tests and CI), 2026-12-29 ~18:00 UTC: APPROVE (READ)
c7.py enospc waits until spare.tmp has its size and no blocks (its fallocate failed and gave the space back) before the
load; a server that ends early now shows its exit code and log. CI: the differential steps move unchanged into a new job
"rust and C++ side by side" (own C++ build of snc_server, snc_witness, snc_ctl); the old job is renamed "rust core".
Both ran green at this head (check-runs API). Note for Fable: if branch protection requires the old job name
"rust core + differential test", it will wait for a check that no longer reports; update the required checks.
No Codex verdict at review time.
