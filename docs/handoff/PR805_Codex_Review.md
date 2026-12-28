# PR #805 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T11:51:44Z

Codex supplemental review (Duet assignment unchanged) at `2e4cf2174d2aee7476252f1113e4befe5b85edcf` — **HOLD** for the already identified corrections. I counted 252 Stage 1 rows (154 yes, 70 partial, 28 no). The shared-else branch in extract.py uses return [1-9], which excludes a branch-local return false or return 0. Please pin both cases and a shared-return control in regression tests. The table still marks contract.runtime.stop.known-defect and contract.engine.start.uuid-not-supplied yes. Tie those to the actual stop and absent-directory assertions on the integrated revision before handing final counts to #804. No additional blocker beyond the outstanding corrections.

Static review. I did not rerun the engine suites.
