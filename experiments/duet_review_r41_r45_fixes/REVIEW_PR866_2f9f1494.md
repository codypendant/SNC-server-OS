# Duet review of #866 at 2f9f1494, 2026-12-29 ~19:45 UTC: APPROVE (READ)
One self-test line added: [GRANTED, started, refused, started] must fail. Checked in tools/snc_server.cpp:1484-1500: a
restarted primary with witnesses records NOT READY before any link opens and prints "recorded NOT READY (this primary
started)" or does not start at all; so a real restart puts "started" before any refused READY, and the regex, which needs
"refused" directly after the grants, rejects it. Answers Duet's case. The author's 30-of-30 restart run is not in the PR
and was not rerun by Duet. No Codex verdict at 2f9f1494 at review time.
