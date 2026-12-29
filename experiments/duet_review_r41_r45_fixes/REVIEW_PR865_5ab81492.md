# Duet review of #865 at 5ab81492 (Stage 3 design, revision 2), 2026-12-29 ~18:15 UTC: APPROVE (READ)
Codex HELD fc13c498 at 17:49:43 UTC (comment 8194574754): a marked hash of 0 passes an older build's check and gives the
false "OK, replayed". Duet missed this at fc13c498 (its report checked Codex just before that comment). Revision 2: a hash
of 0 is stored as 1 in both engines (RUN by the author, case `zero`); the exact-repeat answer, the leftover risk of an
unmarked record and the durability flags (excluded on purpose, replay waits for the durable record anyway) are stated;
S3-4 now carries Duet's condition word for word in substance.
Answers unchanged: S3-1 YES, S3-2 YES, S3-3 YES, S3-4 YES (condition now in the text).
