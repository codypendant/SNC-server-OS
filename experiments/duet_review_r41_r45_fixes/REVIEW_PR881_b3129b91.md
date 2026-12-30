# Duet review of #881 at b3129b91, 2026-12-30 ~04:30 UTC: APPROVE (READ)
One line since 539ada47: test_transfer_room `full` looks for the refund log line in both n.out and n.later (the line can
come before the "space uuid" line that splits them). Both CI jobs at 539ada47 had failed on that line; Duet's report at
03:39 saw them still running.
