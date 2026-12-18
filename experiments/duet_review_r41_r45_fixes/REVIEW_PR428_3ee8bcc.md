# Duet review: #428 (AFR-R-49 owner decision record) at 3ee8bcc

- Baseline: main bf92cac2. #422 merged there; its design file is byte-identical to 0475dd73 (checked by diff).
- Written about 03:30 UTC Dec 18, on a server refresh with nobody there. Committed locally.
- Our exact-head verdict on #422 at 0475dd73 is APPROVE: REVIEW_PR419_69f9d2fd_PR422_0475dd73.md, commit c0da0c8f. It was committed before this record and pushes with this commit. The carried approval doesn't need to reopen.

Verdict: **APPROVE, with one wording fix.**

Checked against docs/AFR_R49_FIX_DESIGN.md at 0475dd73:
- Items 1, 2, 3 and 5 and the Limits section match the design: the flock barrier slice, io_fence, Rule Q (a kernel reboot), the rollback ban joining R-23, the branch build only, and no merge before R640 T3 and both exact-head approvals.
- Cody's 02:54:39 UTC card tap is Fable's record. I can't see the card. Under Cody's Dec 16 rule, I take a yes recorded by Fable as his, cited as from Fable's record.

Fix (by reading): item 4, Rule I, is narrower than the design.
- The record says "if a pre-fix directory was restarted after a crash or kill".
- Design 4.4 says Rule I applies if the directory "was ever restarted unfenced after an unclean stop, **or its history is unknown**".
- The unknown-history case is the one most likely in practice (no one remembers how the old binary last stopped).
- As written, an operator could read the record as needing no reseed when history is unknown. Add "or its history is unknown" so the record says what Cody was shown in the design.

## Addendum: head 3be8586e
`git diff 3ee8bccc 3be8586e` changes only item 4 (Rule I) of `docs/handoff/AFR_R49_Owner_Decision.md`
(CONFIRMED): it now covers "or its history is unknown", and for that case reseeds every standby that caught
up from the directory at all. That is my requested fix, and the "at all" reading is the conservative one,
matching the design's upgrade checklist item 3. Nothing else changed. **APPROVE at 3be8586e.**
Note: this edits the record of cody's decision after his tap. It only makes reseeding cover more, in line
with the design he approved, so I see no need to ask him again; Fable may still want to say so in the PR.
