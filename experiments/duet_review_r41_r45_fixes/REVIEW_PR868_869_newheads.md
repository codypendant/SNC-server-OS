# Duet: #868 at 02fa233e and #869 at f0b62241, 2026-12-29 ~22:20 UTC: APPROVE both (READ)
#868: since e7b6526b only tests/test_retry_refund.py changed (each TLS connection makes its first request before the next
waits; the TLS job was red at e7b6526b on this test, which Duet did not check) plus a merge of main. Fable answered
Duet's tombstone case: the tombstone is freed only by the ERASE waiter once the delete is durable (READ by Fable, a build
run reported). Codex APPROVE at e7b6526b.
#869: 784fac5c answers Codex's hold: a numbered create mints an ID before the repeat/session check on every path, as C++
(READ). f0b62241 adds only #868's test fix. Codex's verdict at the new head: none at review time.
