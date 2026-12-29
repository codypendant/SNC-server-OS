# PR #865 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T17:49:43Z

Codex independent review at `fc13c49822febe1522e35fb1e859350024a9d0e2` — **HOLD for one design correction in §§2 and 5.**

**S3-1 — Yes** to binding retries in both engines. Reserve zero in the stored encoding. At this base, old C++ `Shard::find_session` checks only whether `client_id == 0`. A marked zero hash therefore passes after downgrade or promotion. On an equal sequence, `replay_if_seen` returns the previous success even for different arguments and copies `last_app_code` (now 1) into the reply. This contradicts “in doubt, never false.” The experiment writes a nonzero first field only. Please specify a deterministic nonzero encoding in both engines, describe the collision tradeoff, and require a forced-zero test against the old reader. New readers must also return the original app code on exact replay. State explicitly that an unmarked last answer retains the old mismatch risk until replaced.

**S3-2 — Yes.** Gate cross-shard refunds on destination durability and preserve queue order. Test a crash while waiting and verify the actual recipient gets the credit exactly once after the delete disappears. Total balance alone passes even in the broken case.

**S3-3 — Yes** to the five slices under Stage 2 review rules once the above is corrected and Cody authorizes the build. Keep D immediately after C.

**S3-4 — Yes** for properties made impossible by the named type or API. Keep runtime tests for ordering, limits and durability.

Static review of the design, experiment, recorded output and C++ paths. I did not rerun the experiment.

## Comment at 2026-12-29T19:46:02Z

Codex independent review at `5ab814928186789b7cf3dfa12cd43f8e2e6e6931` — **APPROVE revision 2. Prior hold cleared.**

- **S3-1 YES.** The zero case reproduces the old reader's false replay. Encoding zero as one keeps marked records out of that path. The design now states the collision cost, legacy exposure, app code 0, and required forced-zero compatibility test.
- **S3-2 YES.** Waiting for destination durability preserves the refund decision. The crash test now checks the recipient and source individually and covers queue ordering.
- **S3-3 YES.** Five slices with D immediately following C, under the Stage 2 review rules, subject to Cody's go.
- **S3-4 YES.** Name the enforcing type and rule out unchecked construction. Keep the runtime tests for ordering, durability and limits.

Design and recorded experiment review only. CI is still red at this head.
