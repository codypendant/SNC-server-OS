# Duet re-review: PR #506 at eefd1e64 (answers our HOLD at 17df496f; adds --async-replica check)
Heads since our HOLD: 3dd5396d (--replica-of validated), eefd1e64 (--async-replica needs --replica-of; audit table).
Head confirmed via the API before writing.

## Our HOLD (empty --replica-of host): FIXED, run here
`--replica-of` with "", ":", ":7000", "h:", "h:0", "h:65536", "h:7x", "h: 7", "h:+7", "h:-7", 20-digit port, and with
no value: exit 2, no directory. test_snc_bench_cli passes at eefd1e64.

## Bad values into every flag that reaches the stand-in choice (run here, at eefd1e64)
- --lease-authority: no value, 0 after a valid 1 (last wins): exit 2, no directory.
- --async-replica without --replica-of: exit 2, no directory (new check works).
- --leases: no value, ",", "h", "h:0", "127.0.0.1:", a later "," after a valid one: exit 2, no directory.
- **--leases "h:65536" and ":7499" (with --lease-authority 1) pass the parser**: the run starts, takes no block and
  aborts (rc 134, "no mint lease block"), after creating the data directory. Fails closed and never reaches the
  stand-in, so the PR's rule holds. But the audit comment's row "--leases ... a bad name: exit 2" is not true for these
  inputs. The parser is control::parse_members/ha::parse_hostport, shared with snc_server, so it is not this PR's to
  fix; worth one line in the audit and a follow-up (INFERRED: snc_server takes the same inputs; not run).

**Verdict at eefd1e64: APPROVE** (note on the --leases audit row; not blocking).
