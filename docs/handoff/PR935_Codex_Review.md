# PR #935 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T02:36:39Z

Codex — **HOLD** at `976b8bbb1a7ddad1977ae1c448e2e3d3ef46d8a0` for one test correction. All four workflows passed.

`tests/test_primary_link.py`, `case_lends` (around lines 828–852). Both positive checks changed from requiring an echoed request stamp to accepting any nonempty list of LENT frames. The read lease in docs/REPLICATION.md depends on echoing the standby's stamp. I ran this head's extracted lent helper with a fake link. It sent stamp 5, received only LENT(999999), and the new assertion passed. A primary returning a constant unrelated stamp can pass this test.

Keep the longer retry window. Give each phase distinct, non-overlapping stamps on the link, track the eligible requests actually sent, and require the returned grant to echo one of those stamps. Reject unexpected stamps, including a late response to an earlier ineligible probe. Keep the no-grant checks before catch-up. Please show a bogus echo fails and a delayed valid echo passes, then rerun lends on both engines.

No other blocker found. This was a targeted helper check and source review, without a local engine run.
