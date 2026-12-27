# Duet note on PR 758 (queue, rule 11), and on the decision behind it

- Rule 11: Rust-stage PRs merge on green CI plus Duet's approval of the exact head, without cody's tap or Codex; if
  Duet has not answered within an hour of a push, a fresh independent reviewer's approval of the exact head stands in.
- cody's words verified in the SNC OS chat: 13:40:36, 13:42:27 and 16:31:53 UTC ("2nd option. If duet hasnt answered
  in an hour, keep going"). The rule follows them.
- Review of the decision (cody asked that his decisions be reviewed too): the coordinator's premise at 13:42 was that
  Duet "reviews without being prompted, so it costs no waiting". In practice Duet's watch is hourly and a real review of
  a Rust slice took 20 to 60 minutes today, so the one-hour fallback will often fire. #740 merged under it before any
  Duet verdict. The fallback reviewer should be named and independent of the PR's author session, and its verdict
  recorded on the PR like Codex's and Duet's, so a later Duet look can find it.
