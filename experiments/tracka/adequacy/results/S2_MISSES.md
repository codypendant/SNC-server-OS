# Step-2 L3: the 15 misses

Restate `S2-owner-attempt-kept` (10 runs: A04-0/1, A08-2, A13-0/1, A17-0/2/4/6/8) and Temporal
`S2-owner-merge-reverted` (5 runs: A17 even seeds) put a T-N request into `reconstruct.calls` twice, both under
attempt 1 and the same token: once `unknown` and once `owner:<a>`.

Reading (2026-11-29, Track A owner thread): the checker follows frozen CRITERIA.md `O-4.calls` (`8a0f787`). It
matches each request to one attempt and allows "attempts that match no request" to be `unknown` or `owner:<a>`. The
second entry is such an attempt, so CRITERIA.md accepts these records. They are recorded as **CRITERIA-equivalent
mutants, not checker misses**. The checker is not changed, because forbidding the shape would be stricter than the
frozen text.

Open for Codex and cody: CRITERIA.md could require each (tool, call_id, token, attempt) to appear at most once in
`reconstruct.calls`. That would be a criteria change, and it needs cody's explicit yes. If adopted, it applies to
every arm before any counted run.

The Temporal shape is flagged at A04 and A08 only because there the duplicate changes the entry's last-attempt
outcome, not because of the duplicate itself.
