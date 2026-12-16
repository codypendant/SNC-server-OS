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
