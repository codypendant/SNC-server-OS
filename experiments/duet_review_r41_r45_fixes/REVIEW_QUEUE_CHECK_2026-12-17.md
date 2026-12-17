# Duet queue check, 2026-12-17 ~06:00 UTC

Asked by cody ("Check the review queue, please.", 05:45 UTC) and, through the coordinator, to review AD (#373)
as cody's own decision and to review #383. Main at `fb4f3214` (#373 merged 05:51 UTC). Labels: CONFIRMED (run or
read here), INF (inferred from code read here, not run), HYP (not checked).

Heads checked with `git ls-remote` at 05:59 UTC: #357 `232e4975`, #381 `2597653c`, #383 `b404882f`.

## 1. #381 at `2597653c` (test_xnode X26: time the quarantine from the last binding): APPROVE

- The change is what my X26 finding (`REVIEW_PR380_and_CI_flakes.md`) predicted: the binding can go before the cut,
  so `t0 = cut` was the wrong origin. It now measures from the m0 entry's `bound_ns`.
- Same clock: `bound_ns` comes from `sri_now_ns()` -> `now_ns()` = `std::chrono::steady_clock` (`src/native/runtime.cpp:38`),
  and the test's `Clock` is `steady_clock` (`test_xnode.cpp:75`). CONFIRMED by reading.
- The lower bound still tests the code: the trigger fires at `now - bound_ns >= rel` with `rel` from the code, and the
  test compares with its own `kReleaseMs * 0.9`. A trigger that fired early would still fail it (INF).
- Run here (Release, 3 full `test_xnode` runs): X26 quarantined 605, 606, 603 ms after the last binding (T_release
  600 ms); all of `test_xnode` ok each time. CONFIRMED on this VM; the CI load that produced the 7 ms case is not
  reproduced here.

## 2. #357 code at `c0de4bc8` (TLS process-test suite; handshake-end eventfd): APPROVE, three notes

The new head `232e4975` adds two docs-only commits (`712a5c90`, `232e4975`: a TLS resumption proposal, an
unapplied `.patch` file and one queue row; diffstat checked). This verdict covers the code at `c0de4bc8`; the
resumption proposal is a separate queue row and is NOT reviewed here yet.

- **Bell race: no lost wakeup (INF).** `take()` clears the eventfd, then scans. The handshake thread sets the job
  state (CAS to OK or FAILED) before it rings. A ring that came before the clear belongs to a job the scan already sees
  as finished; a job that finishes after the scan rings again. Level-triggered epoll/poll on the eventfd, cleared only
  by `take()`, which every loop calls on wake.
- **Local run (CONFIRMED, this VM):** `test_tls` passes; `SNC_TEST_TLS=1 ctest -L tls_suite -LE slow -j1` passed
  19 of 19 at `c0de4bc8` (Release, OpenSSL 3.5.10, 308 s). The 9 slow `tls_suite` tests (test_s1, test_health,
  test_fail_closed, ...) were not run here.
- **E1 (minor, INF from code): the seed loop regresses from a 5 ms to a 200 ms pickup for a second handshake.**
  `serve_seed()` takes one `Ready` per loop pass, and `take()` clears the bell first. If two seed handshakes finish
  together, the second waits in `ready_` with the bell cleared until the 200 ms poll timeout or a new connection.
  Every other loop (witness, admin, node links, client port) drains with `for (...; acc.take(r);)`. Fix: drain in the
  seed loop, or have `take()` ring again when `ready_` is still non-empty. Seeding is rare, so impact is small.
- **E2 (minor):** `Bell::Bell()` does not check `eventfd()`. On failure `fd == -1`, poll ignores it, and finished
  handshakes are picked up only on another event (up to 1 s on the witness), silently. It runs at startup, so EMFILE
  is unlikely; a check that dies would make it loud.
- **E3 (for Fable before merge):** the `tls` CI job runs on pushes to main and nightly, not on PRs. The design text
  itself records that `test_s1` health fails its 60 s deadline in TLS mode at this head. So merging as is adds a job
  that is expected to be red on main. Either mark that case as an expected failure with its reason, or leave it out
  of `tls_suite` until resumption (or another fix) lands. A dispatch run on this head (49985253313) had the TLS job
  still running at 05:59 UTC; I have not seen its result.
- N1 (harness, INF): `_Served` fake servers accept plaintext and TLS. A process that regressed to dialing plaintext
  would still pass a test against a fake server. The real servers refuse plaintext, so this only weakens tests that
  use fakes.

## 3. AD (#373, rev 3 at `7cbed367`, merged as `fb4f3214`), reviewed as cody's decision: APPROVE the decision

My earlier APPROVE at `7cbed367` (commit `969a7797`) covered the design's technical rules. This section reviews the
decision itself (cody accepted it on Codex's recommendation), as #383 and cody's words ask.

**Fable's F-1 (own-role restart launders a refused directory): unreachable in today's code, unless the role file is
hand-edited (INF from reading main `fb4f3214`, not run).**
- "Entering the standby role" is decided by `DIR/role` (`engine.cpp:1009`: `entering = role != STANDBY`).
- A directory that ran as a counter primary after being a standby goes through the start barrier, and
  `finish_barrier()` writes role `primary` (`engine.cpp:1506`) before the engine serves. So once any counter ID is
  acknowledged, the role file says `primary`, and a later `--standby` start is "entering", which AD-2 covers.
- Crash between the step 7 commit and that role write: role stays `standby`, but nothing was served, so no ID was
  acknowledged (INF: serving comes after `finish_barrier`).
- Role file deleted: `MISSING` with `kSbRoleTracked` is "entering" too, and `--adopt-role standby` throws on a tracked
  directory (`engine.cpp:986-989`). Malformed: "entering".
- A `--standby` start always has lease blocks (`engine.cpp:749-752` refuses a standby without them), so AD-2 is
  reachable on that path.
- Required for implementation (not AD-3): the design should say in words that "own role" means `DIR/role` reads
  `standby`, and that the role write stays before serving. Fable's tests (AD-T2 and AD-T2c, each followed by the
  AD-T2e remedy, then online and offline promotion, also with the role file removed) should be in the build, with a
  mutation that moves the role write after serving. If the implementation changes the role-write order, F-1 opens.

**Cost (agree with Fable's F-2; for cody).** Today a plain `snc_server` start is a counter primary. Under AD it can
never become a pair or a cluster member, and moving its data means new IDs. That is only acceptable if counter mode
stops being the default before anyone outside the lab founds a directory. I recommend cody ties his yes to: a loud
startup warning in counter mode in the same change as AD-1, and the "blocks from the first start" default as the next
design.

**Alternatives.** B2 (`counter_hi` field) and B4 (a founder registry at the authority) are the only options that keep
in-place standalone-to-HA. The design dismisses B4 as out of scope rather than costed. Not blocking; worth one
paragraph if cody wants the upgrade path back later.

**Residual A7 stands** (directories an older binary already let adopt). Every existing lab directory that ever ran
as a counter primary and later with `--leases` should be treated as suspect, as the design says.

Verdict: APPROVE the decision at `7cbed367`, on the condition above for implementation (state "own role", keep the
role-write order, carry the F-1 tests). Implementation stays on HOLD under #383 until Fable also approves; Fable's
HOLD (F-1) and this verdict disagree on F-1's reachability, and a reproducer in the implementation PR settles it.

## 4. #383 at `b404882f` (adversarial review of owner decisions): FINDINGS

The principle is right, and the quote is cody's (seen in his screenshot of the Codex chat). The rules go further than
his words in two places, and leave three gaps.

- **P1 (needs cody): rule 9 turns two agents into a standing veto with no way out.** "Owner assent ... cannot
  substitute" and "keep implementation on HOLD if either approval is missing" mean Fable or Duet can block any
  architectural decision indefinitely. Cody's words were about "our architectural decision" (AD); "I want any of my
  decisions adversarially reviewed" asks for review, not approval. The charter says cody decides architecture. Suggested
  fix: after objections go back to cody with evidence and options, cody may decide over an objection, and the queue
  records the override and the residual risk. If cody does want a standing two-agent veto, the rule should quote him
  saying so.
- **P2: rule 8 "every SNC decision" has no scope.** It would cover "yes, push it" and "use OpenSSL 3.5". Suggest:
  decisions recorded as "Decided by cody" in docs (architecture, persistent format, wire, security, defaults,
  supported configurations).
- **P3: author independence.** A verdict from the agent that wrote the design is not adversarial. When Fable (or Duet)
  authored the decision, that agent's APPROVE should not count as one of the two; name who replaces it (Codex is the
  obvious third).
- **P4: changed decisions.** "Revisit the affected conclusions" is vague. Tie it to rule 6: a verdict names the decision
  revision, and a new revision of the decision resets it.
- **P5: the queue row is already stale.** It omits Fable's HOLD on AD (posted 05:57 UTC, after this head) and drops
  Codex from "For" although Codex reviewed every AD revision.

Approving #383 does not approve AD, and this verdict on #383 is separate from section 3.

## 5. Not reviewed yet

- #357 S3 TLS session resumption proposal (`712a5c90`, queue row asks Codex and Duet).
- The 9 slow `tls_suite` tests and CI run 49985253313's TLS job result.
