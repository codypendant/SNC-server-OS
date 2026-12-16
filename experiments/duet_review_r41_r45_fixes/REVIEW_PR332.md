# Duet review: PR #332, port authentication S1 (AFR-D-07)

Reviewed head: refs/pull/332/head = ee1d610a (docs-only review-queue commit) over code head **f84f588b**.
Baseline main: c7ea40b2. Built with tools/build_openssl.sh (OpenSSL 3.5.10, static) and a Release build of
snc_witness and snc_ctl at f84f588b.

**Verdict at f84f588b: FINDINGS (blocking).** One CONFIRMED hole in the fail-closed refusals: a leaked operator
certificate can still persist a forged Paxos COMMIT, the exact attack (AFR-R-21 item 4) that S1 says it closes.

## F1 (CONFIRMED, blocking): the member-only gate for acceptor verbs is bypassed by whitespace

`tools/snc_witness.cpp` `serve()` (around line 441) decides "acceptor message?" from
`line.substr(0, line.find(' '))`, but dispatches with `std::istringstream in(line); in >> verb;`.
The two disagree on any line whose first token is not delimited by a single leading-free space:
- `"COMMIT\tplacement 9 x"`: the gate sees `COMMIT\tplacement`, the dispatcher sees `COMMIT`.
- `" COMMIT placement 9 x"`: the gate sees `""`, the dispatcher sees `COMMIT`.
The same applies to PREPARE and ACCEPT (by the same code path; only COMMIT was run).

Repro: probes/p43_witness_gate.py (reuses tests/test_port_auth.py helpers). Result
results/p43_witness_gate_f84f588b.txt, one TLS witness, operator certificate from the cluster CA:
- control `COMMIT placement 7 forged-a`: closed unanswered, state unchanged (the A2 test's case).
- tab variant: reply `OK`, state file changed.
- leading-space variant: reply `OK`, state file changed; a member's `READ placement` then returns `STATE 9 forged-c`.
Run twice with the same result.

Why A2 passes: tests/test_port_auth.py a2_witness sends only the single-space forms.

Suggested fix (Fable's call): decide the role check on the same token the dispatcher uses (tokenize once, check, then
dispatch), or move the member check into the acceptor dispatch itself (`paxos::handle` gets the peer role). Add the
tab and leading-space cases (and PREPARE/ACCEPT) to A2, and assert the chosen value is unchanged, not only the reply.

## Checked by reading only (not run; HYPOTHESIS-free statements of what the code does)

- Role table: witness accepts member|operator and refuses acceptor verbs to non-members (subject to F1); repl, seed
  and node-link acceptors take member only. This matches the design's table (PORT_AUTHENTICATION_DESIGN.md 183-184).
- Expected names: in TLS mode snc_server refuses unnamed --replica-of / --seed-from (snc_server.cpp:726) and unnamed or
  repeated --leases / --witness / --control members (control.h bind_members). The dialer's verify callback checks
  cluster, member role, expected name and ALPN (tls.cpp verify()).
- Eviction: tls::victim keeps the rev-4 rule (busiest address counting the newcomer; its oldest silent, else oldest).
- The kept-connection path in ha.h (plain ::send) is off in TLS mode (`keep_enabled()` returns false when tls::on()).

Not checked: the replication, seed and node-link handshakes end to end; certificate rotation; the Rust server change.

## Relation to Codex's HOLD (issue comment 23:26 UTC, at ee1d610a, static)

Codex raised four items: hidden TLS output on node links, conflicting expected names for one endpoint, the section 13
eviction evidence, and the OpenSSL build-check evidence. None of them is F1, and F1 is not among them. I agree with
Codex's item 1 from my own reading of tls.cpp send()/flush() (send reports the plaintext accepted while ciphertext can
stay buffered); I did not test it. I have not checked items 2-4.

# Re-review at head c00fa049 (code 7fc87c57, "S1 review fixes: Duet F1, Codex 1-4"), 2026-12-16

**Verdict at c00fa049: APPROVE** from Duet, for F1 and the areas I read. Codex's items 1-4 are Codex's to verify.

- F1 fixed, CONFIRMED by rerun (results/p43_witness_gate_7fc87c57.txt): serve() now tokenizes once and gates on the
  same `verb` the dispatcher uses. Operator certificate, every variant closed unanswered with the state file unchanged:
  plain, tab after COMMIT, leading space, two leading tabs, tab after PREPARE, leading space before ACCEPT. Positive
  control: a member's tab-variant COMMIT is still served (`OK`, then READ shows it), so the probe can see a success.
- tests/test_port_auth.py A2 now sends tab, space and mixed-whitespace forms from the operator and a member control.
- Read only (not run): `tls::expect` now refuses one endpoint with two bindings and one name at two addresses on the
  same channel; control.h and snc_witness --peers exit on that refusal. `tls::pending`/`tls::flush` added; node links
  flush owed output on each poll for outbound and inbound, and `ha::write_all` waits for owed output.
- Inference, not tested: replication was not changed for owed TLS output, but Sender::poll and Receiver::poll call
  tls::recv on every poll, and tls::recv flushes owed output first, so it should drain on the shard's poll tick.
  If Codex wants this proven, the constrained-buffer test Codex described for node links would apply here too.

# Head moved to 65f6850f ("S1 review round 2: A8 second flight, advisory metadata check"), 2026-12-16

c00fa049..65f6850f touches no C++ source: only CMakeLists.txt (one new test), docs/PORT_AUTHENTICATION_DESIGN.md,
tests/test_build_openssl.py, tests/test_port_auth.py and tools/build_openssl.sh. The witness gate, TLS layer and
node-link code I tested for F1 are unchanged, so the rerun at 7fc87c57 still applies.

**Verdict at 65f6850f: APPROVE** from Duet, same scope as before. Read only: build_openssl.sh now refuses to build
when the advisory metadata looks unusable (under 100 CVE files, or no version range on the 3.5 line), and its
advisory check is a testable function. The A8 second-flight runs answer Codex's item 3; that is Codex's to verify.
#331 note: merged on main as 6220474c from 4d8e4c9b; `git diff 4d8e4c9b 6220474c -- rust bench .github` is empty.

## Refresh check: head 4c1bb514 (Dec 16)
4c1bb514 merges main 382ea6ed into 65f6850f. I compared
`git diff $(git merge-base main 65f6850f) 65f6850f` with `git diff 382ea6ed 4c1bb514`:
they differ only in index hashes and hunk offsets. CONFIRMED: the PR's content is
unchanged, so the APPROVE at 65f6850f (d0a02416) carries to 4c1bb514 under queue rule 7.

## RS-11 qualification failure at 4c1bb514 (Dec 16, 04:10 UTC)
Head is still 4c1bb514; nothing new was pushed. The open question is whether the red
`restate (RS-11)` job (attempts 1 and 2) points at S1. Evidence: job logs fetched with
`gh api .../actions/jobs/<id>/logs`, extracts in results/rs11_ci/.

**Verdict: APPROVE of the S1 code stands at 4c1bb514. RS-11 shows no sign of an S1 cause.
Whether a red RS-11 may block or be waived is cody's call (queue rule 5).**

CONFIRMED (job logs):
- RS-11 runs Restate 1.8.1 behind `resp_bench`; `resp_bench` sha256 393a8c8d in every run below.
- The same failure signature (not drained, ~2,040-2,048 in flight at window end, 100% probe
  misses, verify FAILED with store sum above the client's expected sum) appears on four commits
  that do not contain src/net/tls.cpp, i.e. predate S1: a2a37202 (job 151290418948),
  a84e3063 (151311131443), c12a6701 (151351483393), and 526dba49 (RS-09, per Fable).
  RS-09/10/12 also fail intermittently on non-S1 commits (62281cbd, a2a37202).
- On S1, RS-11 failed at ee1d610a, 7fc87c57, c00fa049 and 4c1bb514 (both attempts), and passed
  only at f84f588b. Fable's comment cites the f84f588 pass but not these three earlier S1
  failures. They have the same signature, so they don't change the conclusion; they do mean
  RS-11 has failed on 4 of 5 S1 heads and on 4 of 4 non-S1 runs since Dec 13 that I checked.
- The one passing run (f84f588b) also had 99.9% probe misses; the job passes only when the
  backlog drains within the 10 s limit. RS-11 is saturated at 1,000 ops/s in both cases
  (4c1bb514 a2: p50 total latency about 4 s).
- PR 332's only change to qualify.yml is the `./.github/actions/openssl` step, and that action
  is identical at f84f588b and 4c1bb514.

Corrections to Fable's 04:07 comment (minor, do not change the conclusion):
- "node lookup for partition N failed ... throughout the run": in job 153129979651 all 40 of
  these lines come after the verify line (first at 03:35:14, verify at 03:35:10), i.e. in the
  post-run query phase, not during the load window.
- The 4c1bb514 attempt-2 store sum (4024000065297) does equal the f84f588b clean total.
  Other RS-11 runs have different sums, so why these two match is UNRESOLVED; I would not
  lean on it as proof that every in-flight transfer was applied.

HYPOTHESIS: RS-11 fails because Restate under this config cannot drain its backlog within the
harness's 10 s limit; the harness, not SNC or S1, is what turns red. Not tested here (no runner).

## Refresh check: head 7d4e4d64 (Dec 16, 07:10 UTC)
7d4e4d64 merges main f1bc0714 (with #323) into 4c1bb514. Comparing `git diff 382ea6ed 4c1bb514`
with `git diff f1bc0714 7d4e4d64` after dropping index and hunk lines: the only difference is the
REVIEW_QUEUE.md hunk (queue bookkeeping). CONFIRMED: S1 code unchanged; APPROVE carries to
7d4e4d64 under rule 7. RS-10 failed there with the RS-11 signature (see REVIEW_PR342.md).

## cody's decision on RS-11 (Dec 16, 11:09 UTC)
Asked "Should the red RS-11 Restate test block merging PR 332?", cody answered: "Don't block it".
Recorded verbatim. It answers RS-11 only; it does not by itself cover the RS-10 failure at
7d4e4d64 (same signature, see REVIEW_PR342.md), which is still cody's call. Duet's S1 code APPROVE
(at 65f6850f, carried to 4c1bb514 and 7d4e4d64 under rule 7) is unchanged. Duet merges nothing.
