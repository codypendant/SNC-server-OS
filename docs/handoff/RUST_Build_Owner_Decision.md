# Owner decision: finish the Rust engine (RB-1 to RB-8)

**Owner:** cody, project chat, 2026-12-27. Verbatim, in order ("REST" and "codecs" are his phone's spellings of Rust
and Codex):

- 13:27:55 UTC: "Yeah, the REST implementation must match current C++ in every way. There's a GitHub called Rust Anything
  that you can refer to that's used for exactly what we're doing here. I don't know how you do plugins or anything."
- 13:40:36 UTC: "Something we got to remember too is in the Rust transition, you guys will be able to do lots of work
  without my intervention. So the time frame is skewed. Because once we start the transition, you guys can just keep
  transitioning and testing, and you don't need me in that phase. So you guys can get all that work done pretty quick."
- 13:42:27 UTC: "Yes, but I mean, if I don't think you necessarily need codecs at every step of that process, per se. So
  like I said, once it's approved and we move into that stage, then you're not going to need me that much at all. So you
  guys can just keep working and testing, and if it works, just keep going. So like you said, you just need me at the end
  of a stage or something."
- 13:48:06 UTC: "Okay, duets, reviews in. I'm gonna go AFK, so get to work on this Rust, please."

**Reviewed plan:** `docs/RUST_BUILD_PLAN.md` revision 3, PR 736 at `0c620d2f`. Codex APPROVE (comment 8121628489), Duet
APPROVE (`01b0ec4c`).

**The coordinator's reading, told to cody.** cody named no decision by number. The last message is the go for the plan as
all three reviewers recommend it:

| # | Codex | Duet | Coordinator and author | Read as |
|---|---|---|---|---|
| RB-1 one go per stage | yes | yes | yes | Go for Stage 0, then Stage 1 once the new estimate is posted (cody need not answer it), and an early start on the Rust witness |
| RB-2 limit C++ work | yes | yes | yes | Accepted |
| RB-3 same bytes until F2 | yes | yes | yes | Accepted |
| RB-4 exempt only Seastar and the `legacy` switches | yes | yes | yes | Accepted |
| RB-5 Rust witness with today's protocol | yes | yes | yes | Accepted, with the limits named in the plan |
| RB-6 TLS library | defer | defer | defer | Deferred; no TLS library code |
| RB-7 Rust as the default engine | defer | defer | defer | Deferred to its own decision, F2 at the earliest |
| RB-8 meaning of "match in every way" | yes | yes | yes | Same observable behavior and guarantees; known defects fixed in both engines |

**Working rule inside a Rust stage** (the coordinator's reading of 13:40 and 13:42, posted to cody at 13:42:34 UTC):

- A PR merges when its tests pass on both engines, CI is green and Duet has approved the exact head. cody does not tap
  each merge.
- Codex reviews the whole stage at its end, and earlier only a PR that touches a contract, the disk format or the wire
  protocol.
- cody gets the stage result with all three views. Work the plan cannot absorb stops and goes to him.
- This holds for the Rust stages only. C++ PRs keep their rules.

**Not included:** R640 runs, a new outside dependency, a changed contract or format, Stage 2 and later.
