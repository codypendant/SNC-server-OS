# Codex review of PR #240 (SNC judge read bound, card TB-B2-SR)

cody relayed it on 2026-12-06 at 04:05 UTC. It is reproduced verbatim below.

## Record
- Codex reviewed commit d100e4a, which had card TB-B2-SR at rev 3. Verdict: HOLD, targeted corrections only. The judge
  fix is approved technically.
- The corrections are in card rev 5 (`docs/r640/TB_B2_SNC_RECOVER.md`):
  - A: step 6 ends with `STOP` and exit 1 on any mismatch with the original. It writes `step6.ok` only after the
    original is verified, and step 8 publishes nothing without that file.
  - B: step 3 asserts the identity in code. These must equal the original session's identity: the `snc_server` and
    `net_bench` hashes, Profile A, `b2.py`, `b2_snc.py` and `pilot_plan.json`. `changed since freeze` must be empty and
    `dirty` false. Of the engine and harness sources (`src`, `include`, `tools`, `CMakeLists.txt`, the bench C++ and
    headers, `b2*.py`, `bench/durability`, `pilot*`), only `bench/durability/snc.py` may differ from the original
    commit. Step 3 writes `step3.ok` last, and steps 4 to 6 refuse to start without it.
  - C: step 5 launches attempt 2 only once all of these check out: attempt 1 has ended, the retry decision is
    `invalid`, `a2` does not exist yet, the aim is a number, and the directory was created.
  - D: step 8 checks each copy, the manifests, the commit and that the commit holds every file. It pushes, or if
    a first run already pushed the same content it reuses that commit. It then checks that `origin` has the branch at
    that commit, prints `PUSHED <branch> <sha>`, deletes nothing, and can be run again.
  - Ack log and data directory: step 8 pushes the sha256 of every file of each attempt (ack log and the server data
    directory the judge read). The raw files stay on the R640 until the end-of-campaign archive step
    (`docs/r640/README.md`, Raw evidence; cody keeps the install until all testing is finished). No large raw files
    go into the repository.
  - Rev 5 adds the three-way review's findings:
    - "nothing running" is no longer printed while a process runs, and step 7 stops if one does;
    - step 3 asserts the host settings and that no `B2_`, `PG_`, `RESTATE_` or `DLW_` variable is set;
    - the source diff also covers `bench/s6.py`, `bench/profile_check.py` and `bench/root_prep.sh`;
    - step 6 stops if attempt 1 was invalid and step 5 was skipped.
- Three-way review of rev 4: three independent reviewers were each told to break it.
  - Reviewer 1 checked shell semantics on the host.
    - FACT: "nothing running" was printed while a server ran. Fixed in steps 1 and 7.
    - Step 8 could not be rerun after a push. Fixed.
    - Hashing and compression time. Step 1 prints sizes. The compression is gone.
  - Reviewer 2 checked the card against Codex's conditions and the runner.
    - FACT: the ack log alone cannot re-judge recovery, because the judge read balances live. Step 8 now hashes the
      data directory too, and both stay on the host for the archive step.
    - The source diff missed `s6.py`, `profile_check.py` and `root_prep.sh`. Added.
    - The host settings and the environment were checked by eye only. Now asserted.
    - The commit's completeness was not checked. Now checked.
    - A skipped step 5 went unnoticed. Step 6 now stops.
  - Reviewer 3 mutation-tested the test.
    - FACT: 34 of 50 card mutations survived the 14-case test.
    - The test now has 38 cases, with realistic stubs: argv, the environment, both halves of the retry rule, every
      identity field, and each failure point of step 8.
    - A check against rev 5 killed each of these mutations: the ls-remote check, pipefail, launch-before-mkdir,
      identity keys, the dirty check, the step6.ok gate, the commit-completeness check, the step-6 unfinished check,
      step 7's stop and the environment assertion.
- Failure-injection test: `tests/test_snc_recover_card.py` runs the card's steps 3 to 8 as written against a sandbox
  and injects each failure. It runs in the `snc-b2` job of `durability.yml`.

---

SNC — Codex Independent Review, PR #240

VERDICT: HOLD — TARGETED CORRECTIONS ONLY

Reviewed commit "d100e4adf4a35cf053197687aa77ff06fc36f99f".

1. SNC recovery judge — APPROVED

The root cause is confirmed.

"bench/durability/snc.py" previously counted every 256-account chunk against a fixed 1,000-round limit. At 1,001,024 accounts, the recovery judge requires 3,911 chunks, making failure deterministic even without overloaded reads.

The new bound accounts for normal chunks plus retry allowance.

Verified regression coverage:

- 256,261 reads across more than 1,000 chunks pass.
- Overloaded reads are successfully retried.
- Persistent overload still terminates.
- The SNC engine and benchmark workload remain unchanged.

I agree that the two original SNC recovery attempts are harness-invalid, not demonstrated SNC recovery failures.

Preserve their original records. Do not rewrite or delete evidence.

The confirmed SNC capacity of 39,132 ops/s remains valid.

2. R640 recovery card — CHANGES REQUIRED

File: "docs/r640/TB_B2_SNC_RECOVER.md", revision 3.

Finding A — Original evidence integrity must fail closed.

Step 6 prints "ORIGINAL CHANGED" if the SHA-256 verification fails, but the command can still exit successfully.

That permits subsequent steps to continue.

Make any original-evidence mismatch terminate execution with a nonzero exit. Never proceed to result publication after a mismatch.

Finding B — Identity validation must be enforced, not merely displayed.

Step 3 prints a dictionary of "same as original" comparisons but relies on the operator to notice "False".

Make this a programmatic assertion.

Fail immediately if any required binary, Profile A configuration, benchmark client, or frozen harness identity differs.

Also reject unexpected files in the source diff.

Finding C — Attempt 2 launch must be fail-closed.

Step 5 sets the retry aim before creating the second attempt directory.

If directory creation fails, the later "if test -n "$A"" can still launch the attempt.

Require successful validation of the retry decision, computed aim, and attempt directory before launching anything.

Finding D — Evidence publication must be checked.

Ensure a failed evidence copy, integrity check, Git commit, or push cannot be interpreted as successful completion.

Verify the evidence branch was actually pushed and report the commit SHA.

Do not discard local evidence if publication fails.

3. CI status

At review time:

- "ci": PASS.
- "durability": PASS.
- New SNC read-all regression: PASS.
- SNC B2 recovery rehearsal: PASS.
- "tuning qualification": IN PROGRESS.

Wait for the final-head qualification result.

Earlier RS-12 nondrain failures may be unrelated to this patch, but that conclusion needs supporting evidence. Do not suppress a failing check, alter thresholds, or substitute a configuration to obtain green CI.

4. Replacement recovery measurement

The recovery-only approach is accepted.

Preserve these parameters:

- SNC Profile A.
- Existing capacity: 39,132 ops/s.
- Recovery offered rate: 31,305 ops/s.
- One million accounts.
- Eight approved PILOT-L server cores.
- SIGKILL target: 130 seconds.
- Accepted kill window: 120–140 seconds.
- Settlement limit: 600 seconds.
- One retry only for an invalid attempt.

Do not repeat the capacity campaign.

Do not modify the SNC engine, baseline selections, SLOs, or comparison thresholds.

Keep the corrective measurements in their own evidence directory and results branch. Maintain the original 19-run SNC history unchanged.

Because the R640 installation is temporary, ensure the complete recovery evidence, including the acknowledgement log or an independently accessible immutable archive, is retained before the host is destroyed. A checksum alone does not permit independent reconciliation.

5. Root access

PR #241 is merged. The owner explicitly accepted passwordless sudo on this disposable R640 installation.

I accept that recorded decision. No further root-policy changes are requested.

6. Required handoff

Complete the targeted card corrections and verify them with failure-injection tests.

Bring back:

1. Updated PR #240 head SHA.
2. Passing final-head CI and qualification results, or a documented disposition of any unrelated infrastructure failures.
3. Verified fail-closed execution card.
4. Three-way review evidence.
5. Confirmation that the original SNC results remain immutable.

Final disposition: The code fix is approved technically. PR #240 is held for execution-card corrections and completion of qualification.

Do not begin the R640 recovery-only run until the corrected card is reviewed and the owner gives final execution authorization.

No additional scope expansion is requested.
