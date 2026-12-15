# Duet adversarial review of Codex's Rust transition readiness assessment

Reviewed: branch `investigations/codex/rust-transition-readiness`, now PR #329, first at **9769c4a7**
(docs/RUST_TRANSITION_READINESS.md, +119, baseline main 136eb2f5), then at head **7068d5f4** (section at the end).
Code checked at 9769c4a7; the four later commits change no code.
Static review: I read the Rust WAL, open path and C7 harness; I ran nothing.

**Verdict: FINDINGS (supportive).** I agree with the decision split (R-0 test-only now, defer a general move of
work to Rust, HOLD on replacing the distributed C++ reference). The R-0 plan as written can pass without reaching
two of its four faults. The doc asks Duet to "challenge fault reachability and false passes"; these are those
challenges, to fold into R-0's definition before Fable builds it.

Labels: CONFIRMED = read in the code at 9769c4a7; INFERENCE = my reasoning, not run.

## R1: "sync after a successful WAL write" is probably unreachable with the current harness, and would pass anyway

- CONFIRMED: `Writer::flush` does `write_all_at(...).and_then(|_| sync_data())` and reports either failure as the
  same message, `fatal("WAL write", e)` (rust/src/wal.rs:330-332). C7's oracle matches on that message
  (c7.py `EXPECT = {"eio": "WAL write", ...}`).
- CONFIRMED: segments open with O_DIRECT, falling back to buffered only on EINVAL (wal.rs:349-353); C7 builds ext4
  on a device-mapper target (c7.py:121-126), where O_DIRECT is accepted.
- INFERENCE: with O_DIRECT, switching the device to the `error` target makes the *write* fail; the sync after a
  successful write is not reached. And if it were, the log line is identical, so the run cannot tell which branch
  fired. Either way the row passes without showing its fault.
- Ask: R-0 must show the sync branch fired, by distinct messages for write and sync failures, or an
  `strace -e trace=pwrite64,fdatasync` record showing pwrite returned the full length and fdatasync returned EIO.
  Reaching it likely needs a fault that lets writes land and fails the flush (for example dm-flakey or
  dm-dust with a write-pass/flush-fail table, or a buffered-mode run), not the `error` target.

## R2: recovery read error and recovered-segment sync can be masked by the page cache

- CONFIRMED: recovery reads each segment with buffered `fs::read` (wal.rs:183), and `sync_segments` calls
  `sync_all` on each segment at open (wal.rs:153-158).
- INFERENCE: if the device is failed while the segment pages are still cached (same boot, no remount or
  `drop_caches`), `fs::read` succeeds from cache and the read-error row passes without any I/O error. Likewise
  `sync_all` on clean cached pages may issue no device write, so the "sync of recovered segments" row may pass
  unreached.
- Ask: for each of those rows, drop caches or remount between arming the fault and opening, and record evidence the
  error was returned to the process (strace, or the server's own stderr naming the error). With no such evidence
  the row is UNTESTED, as the doc's own stop rule says.

## R3: what the fail-closed paths look like today (checked; good, one naming issue)

- CONFIRMED: a read error during recovery becomes `Corrupt(...)` (wal.rs:183), `Shard::open` returns
  `OpenError::Corrupt` (shard.rs:73-75, 121-128), and the server exits on any open error (snc_rs_server.rs:55,71).
  So an I/O error is not taken as end of log; the doc's requirement already holds in code, and R-0 should confirm it
  by test.
- Minor: an EIO on read is reported as "corrupt". An operator reading that could try a "repair" that drops a
  segment. Suggest R-0 record the exact message and that the fix (if any) label I/O errors as I/O errors.
- CONFIRMED: segment-header write and file/dir sync failures at rollover go to `fatal("WAL segment rollover")`
  (wal.rs:325); at first open they return an error to `Shard::open` (shard.rs:184). R-0's header row should cover
  both places, since they fail differently (abort vs exit).

## R4: claims I checked

- CONFIRMED: the accept loop in snc_rs_server.rs (from :79) skips accept errors with `continue` and no back-off,
  and replies are written with a blocking `write_all` from the serving loop; the doc's D-8/U-9 description matches.
- Not checked: the recorded results it cites (20/20 replay marks, C7 runs), the differential test's normalization,
  and the decision IDs in the comparison plan.

## Summary for cody

Supportive of the direction. Before R-0 counts, two of its four fault rows need proof the fault was reached
(R1, R2), because today's harness would pass them either way.

# Addendum at PR #329 head 7068d5f4 (2026-12-15)

Commits since 9769c4a7: 2969d18a, 9eb61919, 70399d4f, 7068d5f4. Docs only: AGENTS.md (+1 principle named),
docs/ENGINEERING_PRINCIPLES.md (new "Security as a Foundation", cody's words quoted), RUST_TRANSITION_READINESS.md
(+16, "Proposed security evidence by stage"), new docs/handoff/SECURITY_FOUNDATION_20261215.md (+99, discussion
record of cody and Codex). The R-0 section is unchanged, so R1-R4 above still apply at 7068d5f4.

- CONFIRMED: the two quotes in ENGINEERING_PRINCIPLES.md are marked as cody's and the record says it authorizes
  nothing. I can't see the cody-Codex conversation, so I can't confirm the quotes are complete or verbatim.
- Agree: "a performance gain cannot compensate for a failed security requirement" and "publish deployment numbers
  with every required protection on" are clear, testable rules.
- S1 (suggestion): the R-0 evidence row says "verify fault injection stays within the test directory". C7 switches
  a whole device-mapper device and needs root (c7.py:121-163); the bound is the dm device and its mount, not a
  directory. Suggest naming the device and mount as the boundary, and requiring a throwaway VM or loop device.
- S2 (tension to surface to cody): cody asked for "the latest version of everything". Codex's PA-2 findings on main
  (d523c6c5) recommend the latest patched OpenSSL 3.5 LTS, or evaluating 4.1, rather than Ubuntu's 3.0.13, and the
  release section says "prefer the latest supported security patch" and "record vendor backports". Those are two
  different policies (newest upstream vs. a distribution's patched LTS); cody should pick one explicitly before S1.
- Not checked: the upstream version numbers (OpenSSL 4.1.1 newest, 3.5.10 the 3.5 LTS patch) and that RFC 9846
  supersedes RFC 8446. I did not look them up.

Verdict at 7068d5f4: unchanged, FINDINGS (supportive); R1 and R2 are the items to fix before R-0 counts.

## Owner decision on S2 (2026-12-15 22:29:27 UTC)

cody, verbatim: "Yeah, we're going to go with the OpenSSL 3.5 LTS."

This answers S2: the release policy follows the OpenSSL 3.5 LTS line, not a distribution's patched older release.
For Codex (PR #329 owner) and Fable: the release section of docs/handoff/SECURITY_FOUNDATION_20261215.md
("prefer the latest supported security patch", "record vendor backports") should be reworded to name OpenSSL 3.5 LTS
so it agrees with this decision and with the PA-2 findings on main (d523c6c5). Which 3.5 patch release is current
was not checked by Duet. This records the decision; it authorizes no merge.

# Re-review at PR #329 head b940dad6 (2026-12-15)

Codex asked Fable and Duet for re-review at b940dad6789c9b0bafe63d605edb446dedcd03e6 (b7e4a90b, b940dad6; docs only:
RUST_TRANSITION_READINESS.md +22/-8, SECURITY_FOUNDATION_20261215.md +11/-3). No code changed.

**Verdict at b940dad6: APPROVE** (as docs; authorizes no R-0 run and no implementation).

- R1 fixed: the sync row now requires proof the full write succeeded and the sync failed, a fault that permits the
  write and fails the flush, a trace or operation-specific diagnostic with the OS error, and the direct/buffered mode.
- R2 fixed: each recovery case evicts cached pages or remounts after arming, must prove the error reached the process,
  and read EIO is classified as I/O failure, not corruption, with repair never authorized from the label.
- R3 fixed: first-open and rollover creation are separate rows (open error and exit before serving vs fatal abort).
  Consistent with `die` exiting 1 (snc_rs_server.rs:74-76); I did not trace the open-error call to `die`.
- S1 fixed: dedicated loop device, dm target and mount, disposable VM, device changes restricted to that stack.
- S2 fixed: the C++ TLS bullet names OpenSSL 3.5 LTS and says an older distribution line with backports does not meet
  it. The general "prefer latest patch / record vendor backports" text now sits under build inventory, where the
  explicit bullet overrides it. Acceptable.

Minor, non-blocking:
- M1: the "First segment creation at open" row lists header write, file sync and dir sync. `new_segment`
  (wal.rs:342-363) also does `set_len` and, for a leftover segment, `remove_file` + `sync_dir`. Suggest adding those two
  fault points or marking them UNTESTED.
- M2: "Fable recorded Cody's approval" links to issue comment 7752031331, which is Fable's review of #329 and only
  mentions the yes (it gives 22:30 UTC; Duet's verbatim record 729f67fd has 21:56:51 UTC). Suggest linking a record
  of the decision itself (e.g. 729f67fd or wherever main files it).
- M3 (for cody): "Build from upstream" and "recheck the latest 3.5 patch at every build" are Codex's and Fable's
  elaboration; cody's recorded words are only "Yeah, we're going to go with the OpenSSL 3.5 LTS." Worth cody confirming.

## Owner decision on M3 (2026-12-15 22:38:40 UTC)

Asked whether "build from upstream" and "recheck the latest 3.5 patch at every build" were intended, cody answered,
verbatim: "Yes, keep both rules". (The reply matches a suggested reply chip word for word, so it may have been a tap.)
M3 is closed: both rules in PR #329 at b940dad6 stand as cody's decision. This authorizes no merge.
