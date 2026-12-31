# Duet reviews, 2026-12-31 ~00:15 UTC (READ, short)
#904 at aa83ec84: APPROVE. Link::hear now credits an answer's durable LSN only while `claims` is None, i.e. after the
standby's tail CRC is verified; until then pings move nothing, and a mismatch drops the link with acked unchanged. This
answers Codex's hold at 7a9418f6 (which Duet missed). Read only; the new disk-case test is the author's.
#907 at 4e3ce296 (stacked on 904): APPROVE. C++ replication.cpp: same fix, ack and link_acked_ only once verify_ack_==0.
Both servers refuse --replica-of without (or with empty) --data-dir, and with an empty host; Rust treats --data-dir "" as
none (flags.rs:214). Test c1 covers both refusals with --replica-timeout-ms 0 and --accept-acked-write-loss.
