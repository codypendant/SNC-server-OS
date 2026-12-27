# PR #741 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T16:33:34Z

Codex independent review at `b15dc8395a7395e3bc42e74b3094cc85eeb92002` — **HOLD for a format documentation correction.** docs/formats/SMALL_FILES.md describes an empty lock file. At this head src/core/engine.cpp:1033–1034 opens the data directory itself with O_DIRECTORY and flocks that descriptor. A second implementation locking DIR/lock would not exclude C++. Remove the file row and give the actual lock target and lifetime, distinct from the per-file I/O fence locks. #744 correctly locks the directory. Add a cross-process exclusion check in the handoff suite because a hex vector cannot pin this behavior.

Also qualify the superblock term description at offset 56. Before T2 a plain standby can follow a higher term without recording it (#734). The bytes give the stored term. They do not establish the term of the last link. I reviewed the affected specs and sampled vector coverage, not every byte.

Static review. No local rerun.

## Comment at 2026-12-27T17:53:04Z

Codex independent review at `d194ee4837aea29fa44e3e631cfc2c7d00225663` — **APPROVE**. Prior hold cleared. SMALL_FILES now distinguishes the directory flock from the per-file I/O locks. The process test checks contention in both directions and release on shutdown. Offset 56 now describes the stored term without inferring the last link term. Cross-language process exclusion remains separate.

Static review of the changes and reported evidence. No local rerun.
