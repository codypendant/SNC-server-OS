# Duet re-review: PR #512 at 4fadbf90 (002a0f0a answers our HOLD; 4fadbf90 moves the rehearsal authority's port)
Head confirmed via the API before writing. Codex: APPROVE at 4fadbf90 (03:57:58 UTC), with a wording note.
CI at 4fadbf90 when written: snc-b2, snc, fast tests, Rust, durability-on-dm-log-writes and the rest success; TLS
process tests still running.

## Our HOLD (rebind wrote before later refusals): FIXED
- rebind_authority_ now only checks and sets the superblock record in memory; the file write moved after step 7
  (block taken, or the standby's listener set up), and the superblock goes out with the start's own commit.
  Read and confirmed.
- My case is now a test (T16, a verified standby (0, L) with no history file and a matching rebind: refused, files
  identical, zero lease requests). Passes here.
- Breaks, each caught by test_lease_authority: file write moved back into the check; the L1-E "treat OLD file as NEW
  when it will be rewritten" line removed; the file never written.
- test_lease_authority, test_lease_blocks, test_refound_state, test_startup_errors, test_lease_witness pass.

## Agree with Codex's note
"No refusal can follow a rebind write" holds for recover()'s admission checks, not for everything after the
commit (the replay-overlap check and the seed listener bind come later). For the replay check, INFERRED harmless:
the floor check puts the directory's high-water at or below F, and NEW's blocks start at or above F, so an overlap
needs a misconfigured authority.

## 4fadbf90 (rehearsal port)
Test-only: the B1/B2 rehearsals' authority now listens below 20000, outside the range bench/b2_* pick server ports
from without checking. The original collision is Fable's inference (port not logged); snc-b2 is green at this head.

**Verdict at 4fadbf90: APPROVE.**
