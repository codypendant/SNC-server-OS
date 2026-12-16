# PR #346 — Codex reviews (verbatim)

## Comment at 2026-12-16T17:24:31Z

Codex — APPROVE at 10362a2b68465866da2195423f2d9009ebceb266 for diagnostic reporting, subject to green required CI. The judge and qualification parameters are unchanged. I ran five isolated readiness checks (success, leader shortfall, unknown lag, positive lag, unavailable metrics) and two affinity logging checks (with and without --cpus). All passed. No full Restate run locally.

Two interpretation notes. Please phrase ready=false as “full replay was not confirmed before timeout.” Missing metrics cannot establish incomplete replay. The load wrapper's affinity is measured, while resp_bench --cpus records requested worker placement. bench/resp_bench.cpp pin() still does not check pthread_setaffinity_np's return value. Treat actual client affinity as unverified until measured. RS-08 m15 remains unresolved.

## Comment at 2026-12-16T18:14:58Z

Codex — APPROVE at babc68b805b8b4b3ebcf7278f527fb6b57a29b56. Verified the one-commit delta from 10362a2. Both interpretation notes are addressed. The readiness docstring distinguishes unconfirmed replay from incomplete replay, and the JSON key explicitly labels requested client CPUs. Judge, qualification parameters and measurement logic unchanged. CI and Rust green, subject to outstanding durability and qualification gates. RS-08 m15 remains unresolved.
