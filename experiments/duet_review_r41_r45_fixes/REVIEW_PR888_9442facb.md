# Duet review of #888 at 9442facb (Stage 3 result, revision), 2026-12-30 ~07:30 UTC
RUN (script over the document and behaviors.tsv at this head): section 3.2 names 42 distinct rows, all existing, all
Stage 3 "no". Section 3.3 names 105 distinct rows, all Stage 3 (100 partial, 5 no), none overlapping 3.2.
42 + 105 + 23 (Stages 4, 5) = 170 open, as section 2 says.
The 19 operation-code checks: an unknown or transfer-only code is answered before any operation runs (shard.cpp 617-633,
per the author); the author's any_op.py sent every code 0-1100 with malformed arguments, 35,680 requests, same answers
from both servers, and 60,000 more with full outboxes, both still running (RUN by the author, not by Duet). Three of the
19 exist only in C++ debug builds.
Answers: S3-7 YES for the 42 named in 3.2, a single server only (as Codex). S3-8 YES. S3-9 YES (design of Stage 4 only,
RB-6 asked first). S3-10 YES: the 55 as they are and the 50 closed by one more PR before any Stage 4 code; Duet did not
read the 105 one by one.
Codex APPROVE at 98a74e22 (07:21:29 UTC), none yet at 9442facb. CI at 9442facb: all jobs still running at 07:25:33 UTC.
