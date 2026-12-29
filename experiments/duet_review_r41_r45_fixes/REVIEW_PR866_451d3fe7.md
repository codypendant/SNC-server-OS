# Duet review of #866 at 451d3fe7 (two test corrections), 2026-12-29 ~18:15 UTC: APPROVE (READ)
X25 waits for paused AND intake gate closed (WAL buffer full); both hold while the WAL is held. witness_state.only_grants
accepts grants, optionally followed by "READY refused; NOT READY again first" then a re-recorded NOT READY ("this primary
started"/"was promoted") or a grant; a lost-records line or a bare "started" still fails; self-test pins both sides.
Case for Fable (INFERRED): a primary that really restarted between a grant and the stop, and whose first READY after
restart was refused, logs grant / refused / started and would pass as a late reply. Check that the restart's own start-up
lines are in `said` (then fullmatch fails) or that the stop happens before any restart can occur.
