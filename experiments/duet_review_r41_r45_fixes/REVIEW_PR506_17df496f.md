# Duet re-review: PR #506 at 17df496f (answers Codex's re-review HOLD at 98d219ee)
Head confirmed via the API before writing. Codex: HOLD at 98d219ee (00:23:30 UTC), APPROVE at 17df496f (00:40:26 UTC).

## Honest note
We approved 98d219ee (REVIEW_PR506_98d219ee.md). Codex then found that `--lease-authority 0` or `xyz` parsed to 0
and the guard treated it as omitted, picking the test authority. I had broken the guard's conditions but never fed
malformed values to the flags that feed it. Codex was right; that approval is superseded.

## At 17df496f (run here)
- test_snc_bench_cli passes. The new ID check (1-16 hex digits, whole token, nonzero) refuses " 1", "0x1", "0",
  "xyz", 17 digits, "1z": exit 2, no directory. CONFIRMED.
- **Same class, still open: an empty --replica-of host is treated as no pair.** `--replica-of ""`, `--replica-of :`
  and `--replica-of :7000` each run a lone durable node on the test authority: exit 0, data directory created
  (CONFIRMED, three runs). parse() takes the host as `v.substr(0, rfind(':'))` with no check, so an empty host means
  "no replica", and the PR's rule "the stand-in authority only for a lone run that names none" is broken for an
  explicit --replica-of. `--replica-of 127.0.0.1` (no port) is refused, by luck of the host being nonempty. Before
  this PR the same input ran in counter mode (pre-existing parse weakness); now it lands on the stand-in, which is
  exactly what Codex's two HOLDs were about. Fix: refuse an empty host or a port outside 1-65535 at parse, with a
  CLI case ("pair with an empty host": exit 2, no directory, no lease request). Benchmark tool only; no product path.

**Verdict at 17df496f: HOLD** on the empty --replica-of host (small; same rule as Codex's two holds).
