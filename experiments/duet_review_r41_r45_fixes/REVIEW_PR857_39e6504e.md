# Duet review of #857 at 39e6504e (tests only), 2026-12-29 ~14:35 UTC: APPROVE (READ, short review)
New shared tests (bad spares, covered damaged segment, damaged checkpoint incl. at a shard-count change, checkpoint phases
in GAUGES, test_ckpt_cli C6) and a race fix in a_rust_and_a_cxx_server_never_share_a_directory. Difference it found:
an object of another shard in a part is refused by both, but at a shard-count change only Rust refuses; C++ moves it.
Only a forged or defective part makes that; worth a line in the limits. No Codex verdict at review time.
