# D. Test methods for a crash-safe, replicated engine, and intermittent test failures

Worker D, 2026-12-19. Read-only research; nothing in the SNC repo was changed.

## How to read this file

- **Read levels.** READ = I fetched the page and read the relevant part. Every web page was read through a
  fetch tool that returns a model-written digest of the page, not the raw text. So a READ here means "the
  digest of the fetched page says this"; short quotes are as the digest gave them and should be re-checked
  at the URL before they are cited in a design doc. PARTIAL = only part of the page was covered (stated).
  SNIPPET-ONLY = search result only, unverified.
- **UNVERIFIED RECALL** = from my own background knowledge, not confirmed at a source in this session.
- **Application labels.** CONFIRMED = the source itself says the technique solves that class of problem.
  HYPOTHESIS = my inference that it transfers to SNC. UNRESOLVED = not known.
- No code was copied. Licences are as shown on each repository's page on the date fetched.

## What SNC already has (so it is not repeated below)

Read in the clone at `/home/claude/snc-server-os` (FACT = read there):

- `docs/CI.md`: three jobs, all `ctest -j1`; "no test is skipped or retried"; parallel runs failed from CPU
  contention and from a port collision (`tests/test_health.py` `free_block` probes then closes).
  `tests/ports.py` says of itself: "A probe is not a reservation".
- `docs/CI_FAILURE_DIAGNOSIS_20261114.md`: failures correlate with runner class (all q10 failures on Azure
  AMD EPYC 9V45; passes on AWS Xeon 6975P-C); local reproduction used SIGSTOP of a standby for 0.3-2.3 s.
- `docs/handoff/REVIEW_QUEUE.md` rule 9 and rows #416, #418, #412, #409, #450, #453: test_s1 TLS copy-ahead
  about 62.5 s on EPYC 7763 and 43-47 s on Xeon 6975P-C / EPYC 9V45 against a 60 s limit; c4 UNRESOLVED
  (only log capture added); #412 says of port probes "can't reserve across processes"; #419 already used a
  paired ratio gate (10 pairs, max <= 1.5x) for kept connections.
- Mutants are hand-made and recorded per review (for example #441, #431, #424).
- `spec/tla/`: 14 model families checked with TLC, including `Tr*` modules that replay counterexample
  traces *inside the model*. I found no step that checks a trace *recorded from the running C++ or Rust
  engine* against a model (I searched docs for it; absence is my reading, not proof).
- `docs/TRACING.md`: `SNC_TRACE=1` line tracing exists (stopgap), rings proposed.
- `rust/README.md`: a C++-vs-Rust differential test (one random 3,000-step sequence), dm-log-writes and
  dm-flakey jobs that need root on a hosted VM. `docs/STATUS.md`: for C++, "power loss is not tested".
- `docs/ARCHITECTURE_EVIDENCE_AUDIT_20261113.md` line 257: "No model checker or Jepsen-style history checker
  found". `docs/research/README.md` line 120 and `docs/AFR_001_BUILD_VS_REUSE.md` already name FoundationDB's
  simulation as prior art for R07, so FDB is cited below only for what it adds.
- `bench/snc_load.cpp` already writes a `.unknown` file of in-doubt transfers; the check is a conservation
  invariant, not a history (linearizability) check.
- `rust/Cargo.toml` has an empty `[dependencies]` section and a grep of `rust/src/*.rs` for `tokio` and
  `io_uring` found nothing, so the Rust engine is not built on tokio (FACT for those two greps only).

---

## Lead 1. Check traces from the real engine against the TLA+ models (trace validation)

1. **SNC problem.** SNC has TLA+ models (Authority, Combined, Log, LiveGrant, ...) and an implementation,
   joined only by people reading both. Failures like c4 (failover, no logs) and q5_kill_kill (second promotion
   missing) are exactly "the implementation took a path nobody can name". There is no deterministic simulation.
2. **What the sources say.**
   - Cirstea, Kuppe, Loillier, Merz, "Validating Traces of Distributed Programs Against TLA+ Specifications":
     instrument the program at "linearization points" (message send/receive, stable-storage writes), log one
     JSON line per step with the action name and the *updates* to spec variables, merge per-process logs by
     clock, and have TLC check that the trace is a behaviour of the spec ("reduce the problem of trace
     validation to one of constrained model checking"). Variables not logged are left free and TLC fills them
     in. Stated limits: no formal guarantee; "Trace validation might incorrectly accept a trace if the trace
     provides incomplete information"; too little logging explodes the search. It found real discrepancies in
     two Raft implementations and others.
   - Howard et al., "Smart Casual Verification of CCF" (C++ consensus, NSDI 2025): about 15 log statements,
     a deterministic scenario driver that serializes nodes and replaces the wall clock with one global clock,
     a ~400-line Trace spec. Six consensus bugs found before production (five safety, one liveness). Costs
     stated: about one day for the driver and logging, about two engineer-months for the Trace spec. DFS in
     TLC cut one validation from about an hour to under a second. It runs in CCF's CI.
   - etcd-io/raft issue 111: trace points behind a build tag (`with_tla`), traces from a random-fault cluster
     test, validated by TLC; deliberately broken Raft code was caught (a positive control); no real bug
     reported; still open as "nice-to-have".
   - MongoDB's own retrospective is the counter-case: trace-checking their C++ server **failed** after ten
     weeks ("Our traces never matched our specification"); causes named: "It's hard to snapshot a
     multithreaded program's state", and a spec written long after the code at a higher abstraction. Their
     advice: log easily observed events such as network messages, and keep spec and code aligned from the start.
3. **URLs.** https://arxiv.org/html/2404.16075v2 (PARTIAL: first 100,000 of 120,144 characters);
   https://arxiv.org/html/2406.17455v1 (PARTIAL: first 100,000 of 119,092 characters);
   https://www.github.com/etcd-io/raft/issues/111 (READ; etcd-io/raft licence not checked);
   https://mongodb.com/blog/post/engineering/conformance-checking-at-mongodb-testing-our-code-matches-our-tla-specs (READ).
   TLA+ tools licence not checked in this session (UNVERIFIED RECALL: MIT).
4. **How it could apply.** Emit one structured line at each authority event the models already name
   (promotion, grant, degrade, fence, term change, ack position) from `snc_server` and `snc_witness`, in every
   process-cluster test, and replay the merged trace through a Trace module over `Authority.tla` or
   `LiveGrant.tla`. A failing run then says which model action the engine could not have taken, or shows that
   the engine did something the model forbids. SNC's models are message-level and were written with the code,
   which is the favourable case MongoDB describes; SNC's per-core shard design also means most state changes
   happen on one thread, which sidesteps MongoDB's snapshot problem for per-shard events (my inference).
   The existing `Fix* = FALSE` switches and hand-made mutants give ready positive controls, as in etcd.
5. **Label.** CONFIRMED that the technique finds spec/implementation divergence in C++ consensus code (CCF).
   HYPOTHESIS that SNC's models are close enough to the code for traces to match without months of alignment;
   MongoDB shows that can fail.
6. **Read level.** PARTIAL / READ as marked.

## Lead 2. A history checker over SNC's existing process clusters (Jepsen-style, without Jepsen)

1. **SNC problem.** The audit records "No ... Jepsen-style history checker found". `snc_load check` is a
   conservation invariant; q10 showed it mislabels in-doubt transfers as corruption (F2). A conservation check
   cannot see a stale read or a lost acknowledged write that happens to conserve money.
2. **What the sources say.**
   - Porcupine (Go): "a fast linearizability checker"; input is a sequential model as code plus a history of
     operations with call and return times; checks per key if the model gives a partition function ("a
     history is linearizable if and only if each partition is linearizable"); produces an HTML visualization;
     its page claims 1,000x-10,000x faster than Knossos on Jepsen's test data.
   - S2's write-up: they model a stream as a register, log Start/Finish per call, and run Porcupine nightly.
     The key rule for timed-out writes: "the end time of any indefinitely failed `append`s should be set to a
     moment after all other operations complete", and a client that had an indefinite failure must not issue
     more operations. Their first "violations" were this modelling mistake, not a bug in S2.
   - Elle (Jepsen): a transactional checker for black-box histories, "~linear in history length"; usable
     without Jepsen's cluster automation ("you can add Elle as a dependency to any JVM project"; `elle-cli`
     exists). Caveat from its authors: "Jepsen recommends checking reported anomalies by hand."
   - Redpanda (a Seastar C++ system): built its own online checker (Gobekli) that validates linearizability
     "in a streaming fashion with constant memory consumption", limited to reads and conditional writes;
     faults: iptables partitions, kill -9, kill -STOP, disk delays and failures via FUSE, clock jumps.
   - Jepsen's TigerBeetle report: external testing found bugs the simulator missed (for example the VOPR
     "corrupted entire sectors, rather than single bits"), and used SIGKILL, SIGSTOP, partitions, clock
     changes and a file-corruption tool; checkers were Elle plus a 1,600-line model.
3. **URLs and licences.** https://pkg.go.dev/github.com/anishathalye/porcupine (READ; MIT);
   https://s2.dev/blog/linearizability (READ); https://github.com/jepsen-io/elle (READ; EPL-2.0, or GPL-2.0
   with classpath exception); https://redpanda.com/blog/validating-consistency (READ);
   https://jepsen.io/analyses/tigerbeetle-0.16.11 (READ).
4. **How it could apply.** `snc_load` already knows, per transfer, acknowledged / rejected / unknown. If it
   also wrote invoke and complete timestamps and the returned version or balance per operation, the same
   test runs (q5, q10, c4, X-series) would yield a history. A per-object register-with-version model checked
   per ObjectID fits Porcupine's partition rule, and SNC's per-object version numbers make the model small.
   Unknown outcomes must be closed at "after everything else", per S2. This needs Go or a JVM as a test-only
   tool, or a small in-repo checker in the style of Redpanda's.
5. **Label.** CONFIRMED that a history checker catches consistency violations a system's own invariant
   checks miss (Jepsen reports). HYPOTHESIS that a per-object register model captures SNC's guarantees;
   cross-object transfers may need a transactional checker (Elle) instead. UNRESOLVED which.
6. **Read level.** READ.

## Lead 3. Deterministic simulation: what it takes, and what a C++ thread-per-core engine can realistically get

1. **SNC problem.** "There are TLA+ models and a differential test, but no deterministic simulation";
   intermittent cluster failures cannot be replayed.
2. **What the sources say.**
   - FoundationDB: "a deterministic simulation of an entire FoundationDB cluster within a single-threaded
     process"; network, disk and time are modelled; this rests on Flow being the runtime for both production
     and simulation. (Already cited by SNC; nothing new except that the page describes no way of *checking*
     determinism.)
   - TigerBeetle: "an entire cluster, running real code, is subjected to all kinds of network, storage and
     process faults, at 1000x speed"; the simulator is "protocol-aware" and asserts inner invariants, for
     example that every commit matches other replicas' checksums and that "a replica with an intact WAL does
     not need to coordinate with the cluster to recover" (digest wording). Their own lesson, via Jepsen:
     simulated fault *kinds* limit what is found.
   - S2 (async Rust, retrofit): turmoil for the network plus a MadSim-derived layer overriding libc
     (`clock_gettime`, `getrandom`) because turmoil alone "was not comprehensive enough to address what
     arbitrary dependencies may be doing". Determinism is *tested*: a CI "meta test" reruns a seed and
     compares TRACE logs. 17 notable issues found. No effort figure given.
   - RisingWave (madsim): all nodes in one thread; etcd, S3, Kafka replaced by simulators; recovery testing
     took "about two months" of debugging; test time outgrew CI limits; "we have not yet injected failures
     during data modification because these operations are not atomic and idempotent"; they name Meta's
     Hermit as a possible language-agnostic route.
   - turmoil's repository page now lists, besides the network crate, `turmoil-fs` ("Deterministic simulated
     filesystem") with torn writes and `turmoil-io-uring` ("Deterministic simulated `io_uring`"). I did not
     read those crates' code or maturity.
   - ScyllaDB (Seastar): its public testing page lists Jepsen, CharybdeFS (a fault-injecting filesystem),
     Gemini (test against an oracle version), dtest, longevity; **no deterministic simulation is mentioned**.
     But a scylladb-dev patch series adds a Jepsen-inspired randomized nemesis test for *simulated Raft
     clusters* inside one Seastar shard: an "externally ticked `logical_timer`", seeded generators,
     a simulated network with a majority-partition nemesis. At that patch it only printed the history; a
     consistency check was promised as a follow-up (I did not find or read the follow-up).
   - Antithesis: a commercial hosted service; "The Antithesis environment is fully deterministic"; runs the
     customer's containers unmodified; SDKs for C, C++, Rust. Pricing and io_uring support are not on the
     page I read.
3. **URLs and licences.** https://apple.github.io/foundationdb/testing.html (READ);
   https://docs.tigerbeetle.com/concepts/safety/ (READ; https://docs.tigerbeetle.com/about/vopr is only a
   redirect stub); https://tigerbeetle.com/blog/2026-08-20-protocol-aware-dst (READ); https://s2.dev/blog/dst
   (READ); https://risingwave.com/blog/applying-deterministic-simulation-the-risingwave-story-part-2-of-2/
   (READ); https://github.com/madsim-rs/madsim (READ; Apache-2.0); https://github.com/tokio-rs/turmoil (READ;
   MIT); https://www.scylladb.com/technology/testing/ (READ);
   https://groups.google.com/g/scylladb-dev/c/HPd1DOdDzHA (READ);
   https://antithesis.com/docs/introduction/how_antithesis_works/ (READ).
4. **How it could apply.** Every successful whole-system DST I read (FDB, TigerBeetle, S2, RisingWave) runs
   all nodes on one thread over a runtime the simulator owns. SNC's C++ engine uses real shard threads and
   io_uring, so whole-engine DST would mean an I/O and clock seam under the engine: a design change, cody's
   call. The cheaper pattern is ScyllaDB's: simulate only the *protocol layer* (witness Paxos, promotion,
   lease, slot move state machines) with logical time and a simulated network inside one thread, leaving the
   I/O engine to the real process tests. That needs those state machines to be callable without sockets and
   clocks; I did not check how separable they are in `src/`. For the Rust engine, madsim and turmoil do not
   drop in (no tokio); but with no dependencies and one shard, an owned clock/disk/network trait seam is
   small now and expensive later (my inference). Whatever is built, copy S2's meta test: same seed twice,
   compare traces.
5. **Label.** CONFIRMED that DST finds and replays distributed bugs when the runtime is owned. HYPOTHESIS that
   protocol-layer-only simulation is feasible for SNC. UNRESOLVED: the cost of retrofitting whole-engine DST
   onto a thread-per-core io_uring C++ codebase; I found no public account of anyone doing it.
6. **Read level.** READ.

## Lead 4. The 60 s copy-ahead limit and runner CPU classes

1. **SNC problem.** test_s1 TLS copy-ahead: about 62.5 s on EPYC 7763, 43-47 s on Xeon 6975P-C and
   EPYC 9V45, against a fixed 60 s limit; rule 9 exists only to manage this.
2. **What the sources say.**
   - GitHub's runner reference gives only core counts for standard Ubuntu runners (4 CPUs, 16 GB for public
     repositories; 2 CPUs, 8 GB for private). It **does not document a CPU model** and says nothing about
     hardware being the same between runs. So no CPU class is promised.
   - CodSpeed measured it: 10 matrix jobs on the same pinned `ubuntu-24.04` image got one Intel Xeon Platinum
     8370C and nine AMD EPYC 7763; "When and how these are assigned is completely random and just depends on
     the available resources"; cache sizes differ (L2 1280 KiB vs 512 KiB). Their mitigations: larger runners
     (they observed the same machine across 100 runs with 8 vCPUs; their observation, not a GitHub
     guarantee), dedicated machines, or "Detect and log the CPU", which is what they chose.
   - Google: flakiness rises continuously with test size (r² 0.82 with binary size, 0.76 with RAM); 14% of
     large tests were flaky in a week against 0.5% of small ones.
3. **URLs.** https://docs.github.com/en/actions/reference/runners/github-hosted-runners (READ);
   https://codspeed.io/blog/unrelated-benchmark-regression (READ);
   https://testing.googleblog.com/2017/04/where-do-our-flaky-tests-come-from.html (READ).
4. **How it could apply.** (a) A wall-clock limit that sits inside the spread between runner classes is a
   test of the runner; the sources support treating the CPU model as a recorded input (SNC already logs it in
   places). (b) SNC's own #419 gate is the right shape: a paired ratio measured on the same machine in the
   same job (TLS vs plain, max <= 1.5x, zero timeouts). Applying that shape to test_s1's copy-ahead, in place
   of the absolute 60 s, removes the runner class from the verdict while still failing on a real slowdown.
   (c) The 60 s is also the driver's real deadline, so a correctness margin is hidden in a timing test;
   those are two claims and could be two checks: "completes" (generous limit) and "not slower than k times
   the same-run control". I did not check test_s1's state after #419 merged; rule 9 may already be expiring.
5. **Label.** CONFIRMED that hosted runner CPU model varies and is undocumented. HYPOTHESIS that a paired
   ratio fits test_s1. I found no source that names "ratio to a same-run control" as a standard method; that
   framing is SNC's own practice plus my inference.
6. **Read level.** READ.

## Lead 5. Ports: a probe is not a reservation

1. **SNC problem.** Random port blocks probed then closed; `Address already in use` under `-j4`; #412
   (stale peer names after block reuse); serial-only CI as the workaround.
2. **What the sources say.**
   - E. Klitzke, "Binding on port zero": the bind-0, read the number, close, pass the number pattern has an
     unavoidable gap: "the port isn't guaranteed to still be available when the second program tries to use
     it". Recommended instead for tests: an AF_UNIX stream socket in a fresh `mkdtemp` directory, which
     "avoids all race conditions"; on Linux an abstract Unix socket needs no cleanup.
   - GitLab Pages MR 1282: intermittent `bind: address already in use` from hardcoded ports and a fixed
     500 ms wait that "lost the race intermittently"; fixed by asking the OS for a fresh port per listener on
     every start. The author accepts the remaining gap only because those tests run sequentially.
3. **URLs.** https://eklitzke.org/binding-on-port-zero (READ);
   https://gitlab.com/gitlab-org/gitlab-pages/-/merge_requests/1282 (READ).
4. **How it could apply.** SNC's constraint is stricter than these: a node listens on `base + s` per shard,
   so it needs a consecutive block, and port 0 cannot give one. Options, in order of how fully they close
   the race: (i) the harness binds every listening socket itself and the server inherits the open fds
   (nothing to race; needs a test-only "use these fds" start path); (ii) the server binds port 0 per shard
   and prints the bound ports, with peers told afterwards (changes the base+s convention in test mode);
   (iii) keep probing but hold a lock file per block across processes so parallel tests cannot pick the same
   block (closes test-vs-test, not test-vs-other-process). Options (i) and (ii) are not described in either
   source; they are standard practice from my background (UNVERIFIED RECALL) and a product-surface change,
   so cody's call. Also UNVERIFIED RECALL: a private network namespace per test (`unshare -n`) gives each
   test its own loopback so fixed ports never collide; it needs user namespaces, which hosted Ubuntu 24.04
   may restrict; not checked.
5. **Label.** CONFIRMED that probe-then-close races and that removing the gap removes the flake class.
   HYPOTHESIS for the SNC-specific options.
6. **Read level.** READ.

## Lead 6. Reproducing the unexplained failures (c4, X16, q5_kill_kill): what the evidence says works

1. **SNC problem.** c4 failed once with no logs; q5_kill_kill's missing second promotion; X16. The current
   response is log capture and waiting for a repeat.
2. **What the sources say.**
   - Luo et al., "An Empirical Analysis of Flaky Tests" (201 fixes in Apache projects, 161 classified):
     Async Wait 45%, Concurrency 20%, Test Order Dependency 12%. Of Async Wait fixes, explicit wait-for-state
     removed the flakiness in 23 of 42 cases; adding or lengthening a sleep removed it in **0 of 20**.
     "Most flaky tests (78%) are flaky the first time they are written." 96% did not depend on the platform.
     Many Async Wait cases can be made to show by changing one delay. Implication I.12: do not just disable
     flaky tests; 24% of fixes also changed the code under test.
   - Google: about 1.5% of test runs flaky, "Almost 16% of our tests have some level of flakiness", and
     "about 84% of the transitions we observe from pass to fail involve a flaky test"; retry-until-pass and
     quarantine are described with their cost: quarantine "could easily mask a real race condition".
   - rr chaos mode (O'Callahan): plain random scheduling did not reproduce his bug; what did was to
     periodically pick a short interval "during which low-priority threads cannot run even when they are the
     only runnable threads", capped at 20% of run time. Data: at MongoDB, chaos mode reproduced 9 of 13
     failures that developers had needed manual sleep insertion for, and 0 of 5 that nobody had reproduced.
     A December 2026 Chromium study on equal compute: tests reproduced, 239 under rr chaos against 147
     natively (of 265), with rr about 8x slower; "only one data point".
   - Hermit (Meta): deterministic container via syscall interception, seeded chaos mode; guarantee only for
     programs "without external networking"; its repository lists host restrictions and marks record/replay
     experimental.
3. **URLs and licences.** https://huang.isis.vanderbilt.edu/cs8395/paper/flakytest.pdf (READ);
   https://testing.googleblog.com/2016/05/flaky-tests-at-google-and-how-we.html (READ);
   https://robert.ocallahan.org/2016/02/introducing-rr-chaos-mode.html (READ, post body at offset 100,000);
   https://robert.ocallahan.org/2019/01/experimental-data-on-reproducing.html (READ, same);
   https://robert.ocallahan.org/2026/12/effectiveness-of-rr-chaos-mode.html (READ, same);
   https://developers.secure.facebook.com/blog/post/2022/11/22/hermit-deterministic-linux-testing/ (READ);
   https://github.com/facebookexperimental/hermit (READ; BSD-3-Clause). rr's licence not checked.
4. **How it could apply.**
   - rr and Hermit themselves probably do not fit SNC's servers. UNVERIFIED RECALL: rr does not support
     io_uring (I searched and could not confirm or refute it at a source). Hermit's pages do not mention
     io_uring and exclude networked programs from its guarantee. Treat both as "check before spending time".
   - The *idea* in rr chaos mode transfers without the tool: SNC's diagnosis already reproduced q10-class
     and #409-class failures by SIGSTOP of one process for 0.3-3 s. A seeded "starve one node for a short
     random interval" wrapper around the existing cluster tests is the process-level equivalent of chaos
     mode's starvation intervals, and matches what the hosted runners appear to do to SNC (stalls on some
     runner classes). Run as a separate nightly job with the seed printed, it would raise the hit rate on c4
     and q5_kill_kill without changing the gating tests. (HYPOTHESIS; mine.)
   - Luo's numbers back SNC's existing refusal to retry and its #409-style fixes (wait for READY, not for
     time), and say that a sleep-based fix should not be accepted as a fix.
5. **Label.** CONFIRMED that randomized starvation reproduces intermittent failures at a higher rate
   (rr data). HYPOTHESIS that process-level SIGSTOP injection gives SNC the same benefit.
6. **Read level.** READ.

## Lead 7. Mutation testing tools to replace or audit hand-made mutants

1. **SNC problem.** Reviews prove a test "kills" a check by hand-removing it. That shows the chosen mutants
   die; it cannot show which unchosen mutants survive.
2. **What the sources say.**
   - cargo-mutants (Rust): finds "places where bugs could be inserted without causing any tests to fail";
     `--in-diff DIFF_FILE` "tests only mutants that overlap with regions changed in the diff"; warns that
     incremental runs are "not a substitute for a full test run" and that "The diff is only matched against
     the code under test, not the test code". Works best with non-flaky tests.
   - Mull (C/C++, LLVM): `-git-diff-ref=<branch>` restricts mutants to changed lines; marked "an experimental
     feature". I did not read how it integrates with the build (the page read did not say).
   - Dredd (C++, Imperial College): rewrites sources so that all mutants are compiled into one binary, each
     off by default and switched on with the `DREDD_ENABLED_MUTATION` environment variable; a second mode
     records which mutants a test even reaches. Needs `compile_commands.json` and Clang/LLVM 17; "does not
     do mutation analysis itself", so the kill loop is the user's script.
3. **URLs and licences.** https://mutants.rs/in-diff.html (READ);
   https://docs.rs/crate/cargo-mutants/latest/source/README.md (READ; licence not shown on that page, not
   verified); https://mull.readthedocs.io/en/0.26.0/IncrementalMutationTesting.html (READ);
   https://github.com/mull-project/mull (READ; Apache-2.0); https://github.com/mc-imperial/dredd (READ;
   Apache-2.0). dextool mutate and universalmutator: SNIPPET-ONLY, not read.
4. **How it could apply.** Diff-scoped mutation matches SNC's review unit (one PR head). For Rust,
   `cargo mutants --in-diff` on each Rust PR is close to free. For C++, Dredd's one-binary design suits SNC
   best: the cluster tests start real `snc_server` processes, and an environment variable is the only thing
   a process test can pass down cheaply; rebuilding per mutant would be too slow with tests that take a
   minute each. Its coverage mode answers a question hand mutants cannot: "does any test reach this line at
   all". Two limits from the sources apply directly: mutation testing needs non-flaky tests (so run it only
   over the fast tier first), and surviving mutants include equivalent ones, which SNC already records by
   hand ("survives as unreachable", #441). SNC's CMake uses GCC 13.3 in CI (from the diagnosis doc); Dredd
   needs Clang tooling to rewrite sources, and whether the rewritten sources then build with GCC is
   UNRESOLVED (not read).
5. **Label.** CONFIRMED that these tools list untested changes mechanically. HYPOTHESIS that Dredd works on
   SNC's codebase and build.
6. **Read level.** READ, except as marked.

## Lead 8. Crash-consistency testing without root, and what does not fit O_DIRECT

1. **SNC problem.** "Power-loss tests need root and kernel modules" (dm-log-writes, dm-flakey for Rust);
   for C++, "power loss is not tested".
2. **What the sources say.**
   - LazyFS (FUSE): keeps its own page cache and "does not perform background flushes", so a `clear-cache`
     command drops everything not fsynced; also torn single writes (`torn-op`), torn write sequences
     (`torn-seq`), and crash before/after a named operation on a path pattern. Found 8 new bugs (PebblesDB,
     etcd; 4 confirmed) and is integrated into Jepsen. **Stated out of scope: "Solutions that bypass the OS
     cache" such as O_DIRECT**, and metadata durability. Mounting uses FUSE with `allow_other`, which needs
     `user_allow_other` in `/etc/fuse.conf`.
   - ALICE: records the application's syscalls (strace-based), builds the crash states a file-system model
     allows, and runs a user checker on each. Old (Python 2.7), no mmap writes; page does not mention
     O_DIRECT or io_uring. An strace-based recorder cannot see io_uring submissions (my inference, not from
     the page).
   - TigerBeetle/Jepsen: after simulation, real bugs still came from a fault *kind* the simulator lacked
     (single-bit flips); Jepsen used a small file-corruption tool on the data file: bit flips, misdirected
     chunks, and restoring an older snapshot of the file to simulate lost writes.
   - ScyllaDB's CharybdeFS and Redpanda's FUSE disk faults: both Seastar projects inject *errors and delays*
     through FUSE.
3. **URLs and licences.** https://www.vldb.org/pvldb/vol17/p3017-ramos.pdf (READ);
   https://github.com/dsrhaslab/lazyfs (READ; BSD-3-Clause);
   https://research.cs.wisc.edu/adsl/Software/alice/doc/adsl-doc.html (READ; no licence stated);
   https://jepsen.io/analyses/tigerbeetle-0.16.11 (READ); https://www.scylladb.com/technology/testing/ (READ).
4. **How it could apply.** The honest finding is negative: the two best-known rootless tools model the page
   cache or the syscall stream, and SNC writes its WAL with io_uring and O_DIRECT/`RWF_DSYNC`, which bypass
   both. So LazyFS and ALICE would test little of SNC's durable path. What does transfer without root:
   (a) *file-level* fault injection between a kill and a restart, as Jepsen did to TigerBeetle: truncate the
   tail, flip bits, zero or misdirect a block, or put back an older copy of a segment or of one superblock
   copy, then require recovery to return every acknowledged write or refuse by name. SNC's `test_persistence`
   already does one of these (garbage after the last record); this generalizes it, seeded. It tests recovery
   against arbitrary damage, which is stronger than "what power loss can do" and therefore can over-report.
   (b) An in-engine write-layer seam that records writes and fsync marks and replays prefixes: the
   dm-log-writes idea in user space. That is how TigerBeetle and FDB get it, and it is a design change.
   (c) AFR-R-49 (a killed process's in-flight io_uring write landing after the reap) is a reminder that
   kill-based tests and real power loss differ in both directions.
5. **Label.** CONFIRMED that LazyFS excludes O_DIRECT (its paper). CONFIRMED that file-corruption injection
   found recovery bugs simulation missed (Jepsen/TigerBeetle). HYPOTHESIS for (a) and (b) on SNC.
   UNRESOLVED: any rootless tool that models lost writes for O_DIRECT + io_uring; I found none.
6. **Read level.** READ.

## Lead 9. Strengthening the C++ vs Rust differential test: one op sequence, many configurations

1. **SNC problem.** The differential test runs one random 3,000-step sequence against the two engines and
   skips timing-dependent fields (`rust/README.md`: the durable flag on `E_NOT_FOUND` is "not compared").
2. **What the sources say.** CockroachDB's Pebble "metamorphic" test: a seeded generator writes a random
   operation sequence to a file; "Each of the N input operations is issued against each of the M DBs, each
   with their own configuration"; outputs are compared to a base configuration and any difference fails.
   It runs nightly for about six hours and found bugs that "would have resulted in corruption or data loss";
   variants run across previous versions and under the race detector. ScyllaDB's Gemini is the same idea
   against an oracle version.
3. **URL.** https://www.cockroachlabs.com/blog/metamorphic-testing-the-database/ (READ);
   https://www.scylladb.com/technology/testing/ (READ).
4. **How it could apply.** SNC has an unusually good oracle (a second implementation). The Pebble pattern
   adds a second axis that needs no second implementation: the same saved sequence against one engine under
   configurations that must not change results (shard count 3 vs 4, checkpoint interval, plain vs TLS, with
   and without a restart or a kill at step k, primary vs promoted standby). Disagreement between
   configurations of the *same* engine has no "which one is the spec" question. Saving the sequence to a
   file also gives replay, which the current in-test generator may or may not give (not checked).
5. **Label.** CONFIRMED for Pebble. HYPOTHESIS for SNC.
6. **Read level.** READ.

## Lead 10. Spec-driven control of an unmodified implementation (SandTable), and Stateright

1. **SNC problem.** Same gap as Leads 1 and 3: models and code are not mechanically linked, and the
   implementation cannot be steered into a model's interesting interleavings.
2. **What the sources say.** SandTable (EuroSys 2024): explore the TLA+ state space, then replay chosen
   traces on the real system and compare variables; determinism comes from outside: "The interceptor runs
   inside the target system's address space and controls nondeterminisms by preloading shared libraries"
   (about 20 POSIX calls, virtual time via `clock_gettime`), with a transparent network proxy. Targets
   included C systems (WRaft, RedisRaft, DaosRaft); 23 bugs, 18 new; per-system effort in the paper's table
   is 2-17 person-days for the spec and 1-15 for conformance. Stated limits: thread interleaving is not
   modelled, and unmodelled components are not tested. Stateright (Rust): an actor library with an embedded
   model checker and a linearizability tester; the checked actors "can also be run on a real network";
   liveness checking "experimental/incomplete".
3. **URLs and licences.** https://marshtompsxd.github.io/pub/sandtable.pdf (PARTIAL: first 100,000 of
   104,292 characters; I did not check whether SandTable's code is public or its licence);
   https://github.com/stateright/stateright (READ; MIT).
4. **How it could apply.** SNC already has an in-process TCP fault proxy (`tests/link_proxy.h`: PASS, HOLD,
   DROP, STALL per direction). That is the network half of SandTable's control. A model counterexample
   (the `Tr*` traces) could be turned into a proxy script that forces that message order on a real cluster:
   a scripted, repeatable version of what X-series tests do by hand. The LD_PRELOAD half would not see
   io_uring I/O (my inference), so only timers and the network are steerable this way. Stateright is
   relevant only if the Rust engine's future replication layer is written as actors from the start.
5. **Label.** CONFIRMED for the systems in the paper. HYPOTHESIS for SNC.
6. **Read level.** PARTIAL / READ.

## Lead 11. Concurrency checkers for the Rust engine's own threads (loom, shuttle)

1. **SNC problem.** No TSAN run is on record in CI (`docs/CI.md`); the Rust engine will grow a pipelined
   commit (B-2).
2. **What the sources say.** Shuttle (AWS): randomized schedule testing for Rust; "Shuttle is not sound" but
   "scales to much larger test cases than Loom"; includes PCT ("A Randomized Scheduler with Probabilistic
   Guarantees of Finding Bugs"); "allows us to reproduce failing tests deterministically"; needs `std`
   concurrency imports swapped for its own.
3. **URL and licence.** https://github.com/awslabs/shuttle (READ; Apache-2.0). loom: SNIPPET-ONLY, not read.
4. **How it could apply.** For the Rust commit pipeline and any lock-free queue between shard and WAL
   writer: small, deterministic, replayable schedule tests. Not for cluster behaviour.
5. **Label.** CONFIRMED by the tool's own claim for Rust concurrency code. HYPOTHESIS for SNC.
6. **Read level.** READ (shuttle only).

---

## Pages that tried to direct me

None. No fetched page contained instructions addressed to an automated reader that I noticed.

## Could not reach / only partly read

- `gh api` for repository licences and activity: refused for every outside repository (session has access
  to the SNC repo only). Licences above are from each repository's web page; where a page did not show one
  I say so. Last-commit dates and maintenance status were **not** verified for any tool.
- https://docs.tigerbeetle.com/about/vopr : redirect stub only; read the target page instead. I did not read
  TigerBeetle's VOPR source or internal docs.
- arXiv 2404.16075v2 and 2406.17455v1, and the SandTable PDF: only the first 100,000 characters of each.
- rr and io_uring: two searches, no authoritative page found. The statement that rr does not support
  io_uring is UNVERIFIED RECALL.
- Hermit and io_uring / multi-process networked servers: not stated on either page read. UNRESOLVED.
- Antithesis: pricing, kernel-feature support (io_uring, O_DIRECT): not on the page read. UNRESOLVED.
- Mull: how it hooks into a CMake/GCC build was not on the pages read. dextool mutate, universalmutator,
  loom, Kani, Knossos, Jepsen's `local-fs`/`jepsen.lazyfs`, CrashMonkey: search results only, not read.
- ScyllaDB's follow-up that adds the consistency check to its simulated Raft nemesis test, and the test's
  current source: not found / not read. Redpanda's current testing practice (the post read is from 2020).
- The Will Wilson Strange Loop talk: not watched or read; only FDB's documentation page was read.
- Per-test network namespaces on hosted runners, fd-passing start paths: no source read (UNVERIFIED RECALL).
- In the SNC clone I read the named docs in part (first 60-120 lines of the root-cause docs and the top of
  the review queue), not every line; I did not read `src/` to judge how separable the protocol state
  machines are, nor test_s1's state after #419.
