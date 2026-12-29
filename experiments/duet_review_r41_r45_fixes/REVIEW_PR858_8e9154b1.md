# Duet review of #858 at 8e9154b1 (Rust Stage 2 result, docs), 2026-12-29 ~14:35 UTC: APPROVE (READ)
Answers, section 5:
- S2-8 YES (rows not checked one by one by Duet).
- S2-9 YES.
- S2-10 YES, as S1-8 (numbers read in both sources stay partial in the list).
- S2-11 YES. 2.1 matches Duet's reviews where Duet looked (#843 drain phase; #845 wal/ sync; #849 dir sync per removal).
- S2-12 YES to a narrower check than asked: forgery is out of scope (agree), but each part's header already carries its
  start_lsn and neither engine compares it with the manifest's (Duet, #840). That free comparison catches a defective
  writer, which is an accident a checksum can't. List the forgery as a limit.
- S2-13 YES, design first; AFR-R-05 and X-21 as separate questions.
No Codex verdict at review time.
