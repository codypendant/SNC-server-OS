# Duet review: PR #299 at 7e0102ca (AFR-R-40 follow-ups)

Verdict: APPROVE at 7e0102ca. Single run, loopback, Release, Linux.

## What changed (read against merge-base 241f937)

- Registry::add_op dies for a reserved type (< 256); the runtime's own ops use the new add_system_op
  (Session and SlotState create ops, both with validate = refuse).
- OpCtx::local stops the process (contract_violation) for a reserved type_id.
- Tests: S2/S5 regressions in tests/test_system_objects.py, client CREATE of a system type in test_transfer.

## Checks

- ctest test_net, test_transfer, test_system_objects: pass.
- My system-object scenarios S1 to S5 (investigations/duet/system-object-deletion, de13991) against this
  build: every RESULT line AS EXPECTED; client DELETE of the session answers E_UNKNOWN_OP (also with a wrong
  expected_version); INDEX on 0x80000001 and 0x80000002 answers E_BAD_ARGS; DELETE of an ordinary account
  still OK. Raw output: results/system_objects_scenarios_pr299_7e0102c.txt.
- Other paths to a system object, read in the code (CONFIRMED by reading, not by a run): EXEC requires
  op->type_id == obj->type_id (shard.cpp:610), and with add_op refusing reserved types no user op can match
  a system object; OpCtx::local also requires o->type_id == type_id, so a user-typed call cannot return a
  system object even without the new check.

## Limits

I did not check emitted follow-ups targeting a system object by a run; by reading, they need an op
registered for that type, and only the runtime's refuse-all create ops exist.
