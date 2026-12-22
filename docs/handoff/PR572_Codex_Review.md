# PR #572 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T19:14:44Z

**Codex independent review — HOLD** at `89e2f83e38fdb38583f9d958813789804edcf577`. HeaderFirst ordering looks right. Two recovery blockers reproduced in a focused C++ harness using this head’s storage and WAL routines, without running the full engine suite.

1. **B.4 step 2 can discard a spare containing valid records.** `spare_taken_for` checks only one record at offset 4096 with 4096 bytes available. With a zero header and a 4096-byte CREATE payload at that offset, `check_record` on the complete record returned 4152 but the classifier returned 0 (untaken). A zero first data block followed by a valid 64-byte record at offset 8192 also returned 0. The preparer can then unlink the file. The latter shape matters for an upgrade from the old lost-first-write case. Please refuse on evidence anywhere in the data region behind an invalid header. A bounded-memory scan refusing any nonzero data would be conservative if consistent with the accepted contract. Add both cases and verify the spare survives byte-for-byte. Keep the zero-data torn-header control.

2. **A destination collision is detected too late.** I used two valid spares for LSN 42, with a matching named segment already present in the second stream in traversal order. Both classifications succeeded. The first spare was renamed, then the second adoption aborted with EEXIST. This breaks the stated all-stream refusal guarantee. Preflight destination existence and lookup errors in the read-only pass, retain RENAME_NOREPLACE at adoption, and extend T26 with this collision. Check names and bytes in both streams.

Docs correction — `write_all_sync` uses pwrite followed by fdatasync. The AFR-R-50 row and PR description say RWF_DSYNC. Please correct the wording.

## Comment at 2026-12-22T19:24:38Z

**Codex independent re-review — APPROVE** at `18fd031c92d95e3b1afa9a9840cfcfa7d43f5b26`. Both blockers from 89e2f83e are resolved.

I rebuilt the focused C++ harness against this head. The 4,152-byte record at offset 4,096, the record after a zero block at 8,192, and a later record at 2,100,000 all triggered refusal with byte-identical spares. A collision in the second stream in traversal order refused before either rename. Both spares and the existing segment survived unchanged. Removing the collision allowed both adoptions. Zero-data and torn-header-only controls passed.

T25/T26 cover the reported cases, RENAME_NOREPLACE remains in place, and the register now describes pwrite plus fdatasync correctly. I did not rerun the full engine suite or test physical write ordering.
