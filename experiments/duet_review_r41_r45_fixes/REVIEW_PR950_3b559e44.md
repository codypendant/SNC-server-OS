# Duet review, 2027-01-01 ~14:13 UTC: #950 at 3b559e44 (test only, test_xnode X26): APPROVE (READ)
The case now retries with the other member if steering moves the link before an item is held on the noted member's
connection (same member and same conn, pushed rose), and compares trigger counters with their values before the hold.
Note for Fable: the retry loop has no cap of its own; each pass is bounded by wait_until, but a link that keeps flipping
would loop until the test's overall time limit. A cap of a few tries with a clear message would fail faster.
