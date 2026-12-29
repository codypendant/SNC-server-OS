# Duet review of #865 at fc13c498 (Rust Stage 3 design), 2026-12-29 ~18:00 UTC: APPROVE (READ)
S3-1 YES: binding the last answer to a hash of the request in the existing client_id field, marked by last_app_code=1,
keeps the record size, refuses a differing resend with E_BAD_ARGS without running it, and an old build answers
E_SESSION_EXPIRED (in doubt, never a false "done"). Case for Fable: the hash leaves out the durability flags; check that a
resend differing only in those is meant to replay (it will).
S3-2 YES: the refund waits for the delete it was decided on, in log order; only refused transfers pay one log write.
S3-3 YES, under the Stage 2 merge rule.
S3-4 YES with a condition: a type counts as showing a rule only if no public constructor or unsafe path builds it
without the check; name that in the row.
No Codex verdict at review time.
