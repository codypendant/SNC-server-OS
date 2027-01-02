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

## Stage 1 accepted, Stage 2 started (2026-12-28)

The result of Stage 1 is `docs/RUST_STAGE1_RESULT.md`, PR 804 at `82534e5e`: Codex APPROVE (comment 8162706031), Duet
APPROVE (`efa8c43d`). cody's answers:

- 20:06:45 UTC, on the card with the eight answers: chose "Accept all eight, start Stage 2".
- 20:06:55 UTC, verbatim: "Yes, I'm going to go with your the team's recommendations on all 8 points."

| # | Codex | Duet | Accepted |
|---|---|---|---|
| S1-1 exempt the 6 out-of-memory rows | yes, heap limit only | yes | Yes, for the heap limit only |
| S1-2 exempt the 19 rows that cannot happen or are not offered | yes | yes for 18; `config.mint_local` not given | Yes, all 19 |
| S1-3 a new status for "ran but could not report" | no | no | No |
| S1-4 correct the listed C++ differences before Stage 2 | no | no | No; the stop that can hang stays recorded |
| S1-5 go for Stage 2 | yes to planning | yes | Yes; both entry questions are settled before code |
| S1-6 accept the nine broken builds no test catches | yes | yes | Yes |
| S1-7 a test on Rust alone for the check against repeated IDs | yes | yes | Yes |
| S1-8 exempt the 22 rows whose number is not shown exactly | yes | yes | Yes, the named 22 only |

**S1-2.** Codex and the author recommended all 19 rows. Duet said yes to 18 and left out `config.mint_local` without a
reason; that stands. The split was put to cody: by the coordinator's account (2026-12-28 20:47 UTC), its project-chat post
with the three-way table said that Duet leaves one default setting out without a reason, that Codex checked that the
server always overrides it, and that the coordinator would accept all 19. cody's message of 20:06:55 answers that post.

**Not included:** RB-6 and RB-7 stay deferred. No R640 run, outside dependency, changed contract or format, C++ change,
or later stage is covered.

## Stage 2 design accepted, building started (2026-12-28)

The design is `docs/RUST_STAGE2_DESIGN.md`, PR 827 at `dda90e9b`: Codex APPROVE (comment 8165409172), Duet APPROVE
(`50c8f1b0`). cody's answers:

- 22:55:58 UTC, on the card "Accept the Stage 2 design, merge PR 827 and start building?": chose "Accept all three,
  start Stage 2". Its text: "I merge PR 827 and build Stage 2 in Rust. The C++ repairs become their own pull request,
  which still needs both reviews and your merge tap."
- 22:56:10 UTC, verbatim, to the coordinator's project-chat post with the same three items: "Yes on all."

| # | Codex | Duet | cody |
|---|---|---|---|
| S2-1 rule C replaces Rust's 2 MiB check (changes D02-1) | yes | yes | Yes |
| S2-2 rule E, a stream's log must reach its checkpoint | yes | yes | not asked, both agree |
| S2-3 C++ repairs as their own PR: rules C and E, gap-free replacement of a segment, a checkpoint at a start without one | yes | yes | Yes |
| S2-4 rule L, leftover streams after a change of shard count, both engines | yes | yes | Yes |
| S2-5 only the newest segments gone stays a stated limit | yes | yes | not asked, both agree |
| S2-6 XXH3-64 written in safe Rust | yes | yes | not asked, both agree |

**Not included:** RB-6 and RB-7 stay deferred. No R640 run, outside dependency, changed byte format, other C++ change, or
later stage is covered.

## S2-7 accepted (2026-12-29)

S2-7 was added with slice A: after the zeros that fill up a block, a reader goes on only if the next block begins with a
frame of this segment (AFR-R-66). Codex: yes (PR 834, comment 8169697492). Duet: yes, with four conditions
(`4a3ef175`, `REVIEW_PR834_rulec2_S2-7.md`). The coordinator put it to cody at 01:19:49 UTC with "I recommend yes, with
Duet's conditions taken on", together with the prompt for both reviewers. cody, 01:23:05 UTC, verbatim: "Yes, on both."
At 01:23:20 UTC, verbatim: "I meant yes to your question." The coordinator reads this as yes to S2-7 with the four
conditions, and told cody so.

1. A torn tail is counted as C++ counts it: one, unless the next block is all zero.
2. In C++ the shared `SegmentWalk` changes, because catch-up reads with it too.
3. Both engines run the same tests: the two `padding_jump` cases, and a frame with another segment's nonce behind the
   zeros.
4. AFR-R-66 stays open until both engines have the rule.

It ships with S2-3 and S2-4 in the C++ repair pull request, which needs both reviews and cody's merge tap.

## The second part of rule C accepted (2026-12-29)

Slice A (PR 834) added a case to rule C that the accepted design did not have: a start is also refused if both frames of
the flush in which the log ends are left behind the end, because reading then stopped in the flush before, which was
acknowledged (`docs/RUST_STAGE2_DESIGN.md` section 2, "Second part"). Codex approved it (comment 8170326161) and so did
Duet (`9074419e`; 342 of 342 damaged logs refused, 0 of 545 healthy ones). The coordinator put it to cody at 01:41:59
UTC as one more kind of damaged log end that Rust refuses to start on, and recommended yes. cody, 01:42:30 UTC,
verbatim: "Going with your recommendations."

**A log that ends before what its checkpoint shows was on disk, 2026-12-29.** PR 837 brought two rules that were not in
the accepted design. Rust refuses to start if a stream's log ends before the checkpoint's start, or before the newest
change in one of its images (design, section 3, "Added with slice B"). And a first start cut short goes on from
generation 2 only if a valid generation 1 is still in `superblock.b`. Codex (comment 8173072284) and Duet
(`REVIEW_PR837_a450e861.md`) approved both in the code. The coordinator put them to cody at 04:09:12 UTC, with the cost:
Rust can refuse a healthy C++ directory after a crash, seen only with a much longer commit delay than the default, and
one C++ start cures it. It recommended yes. cody, 04:09:42 UTC, verbatim: "Yes."

## The C++ repairs and the result of Stage 2 accepted (2026-12-29)

- 14:50:17 UTC: cody chose "Merge PR 849" on a card that asked "Merge PR 849, the C++ repairs, once its checks are
  green?".
- 15:01:59 UTC: cody chose "Accept all six, start Stage 3 design" on a card that asked "Accept the Stage 2 result with
  all six recommendations, and start Stage 3's design?". The card said that Stage 3's design starts once PRs 849 and 857
  are merged, and "No Stage 3 code yet." S2-8 to S2-13 are therefore accepted as `docs/RUST_STAGE2_RESULT.md` recommends
  them. S2-12 is the check that a checkpoint part starts where its manifest says, in both engines; its C++ half needs
  both reviews and cody's merge tap.
- 17:52:07 UTC: cody chose "Merge PR 863" on a card that asked "Merge PR 863, the startup check, once its checks are
  green?". PR 863 is S2-12.

## The Stage 3 design accepted (2026-12-29)

19:47:49 UTC: cody chose "Accept all, start Stage 3" on a card that asked "Accept the Stage 3 design with both
corrections, and start building it?". The card said: "I merge PR 865 and build the 5 Rust parts under Stage 2's merge
rule. Both corrections go into Rust and C++. The C++ PR comes back to you to merge." S3-1, S3-2 and S3-3 of
`docs/RUST_STAGE3_DESIGN.md` are therefore accepted as recommended.

## The C++ corrections of Stage 3 (2026-12-29)

- 22:08:20 UTC: cody chose "Merge PR 868" on a card that asked "Merge PR 868, the C++ corrections for retries and refunds,
  once green?".
- 22:37:02 UTC: cody chose "Yes, correct both in C++" on a card that asked "Correct two more C++ transfer defects the way
  Rust already does?". The card said: "I open one C++ PR. Codex and Duet review it, and it merges only after your
  separate merge tap." The two are S3-5, a received transfer that stays on record once its source is deleted, and S3-6,
  a refund that turns a full balance negative (PR 871).
- 2026-12-30 01:57:59 UTC: cody chose "Merge PR 874", the pull request with both.

## Stage 3 accepted, the design of Stage 4 started (2026-12-30)

07:27:55 UTC: cody chose "Accept all, start Stage 4 design" on a card that asked "Accept Rust Stage 3, start designing
Stage 4, and merge PR 888?". The card said: "S3-7 to S3-10 are yes. 888 merges once green. 50 open tests come in one more
PR before any Stage 4 code; any row no test can show comes back to you by name." So, as `docs/RUST_STAGE3_RESULT.md`
recommends them:

- S3-7: the 42 rows named in its section 3.2 are exempt, for a server on its own. `layout.account.SeqArgs` is open again
  in Stage 5, where those bytes travel between nodes.
- S3-8: the differences of its section 3.1.
- S3-9: the go for the design of Stage 4, and only for that. The TLS library (RB-6) is a question of its own.
- S3-10: the 55 rows named in its section 3.3 are accepted as they are. They keep their state in the list, because
  accepted is not shown.

## The Stage 4 design accepted, and the TLS library (2026-12-30)

15:06:04 UTC, on the card "Start building Rust Stage 4, two nodes as a pair, without TLS?": cody chose "Accept all, start
Stage 4". So, as `docs/RUST_STAGE4_DESIGN.md` recommends them:

- S4-1: the go for slices A1 to D3, in that order. Each needs both reviewers' approval of the exact head and no merge
  tap.
- S4-2: the bounded receive of a standby (section 3), in both engines. The C++ part is a pull request of its own, with
  both reviews and cody's merge tap.
- S4-3: pairs without witnesses stay as they are, with their stated limits.
- S4-4: Codex and Duet both review every slice.

15:06:06 UTC: cody chose "Yes, if it passes" on a card that asked "Choose rustls for the Rust side's TLS, if it passes our
comparison?". The card said: "I compare it with OpenSSL against the limits in PR 890. If it passes, it becomes the Rust
engine's first outside library. If not, I come back with the numbers." The limits are in section 6 of the design. This
is no go for TLS code before the comparison has passed.

## The last 12 rows of Stage 3 (2026-12-30)

15:06:04 UTC: cody chose "Accept all, start Stage 4" on a card that asked "Start building Rust Stage 4, two nodes as a
pair, without TLS?". The card said: "S4-1 to S4-4 are yes and PR 890 merges. 7 Rust parts, both reviewers on each. The
standby memory limit also goes into C++, with your merge tap. The 12 rows are exempt."

The 12 are the rows named in section 3.4 of `docs/RUST_STAGE3_RESULT.md` without the 3 that wait for Stage 4 and the 4
that wait for Stage 5: `field.snc_server.HEALTH.ckpt_sync_writes`, `gauge.ckpt_sync_writes`,
`gauge.ckpt_sync_writes_total`, `text.shard.snapshot-e940`, `text.snc_server.dsync-legacy-776d`,
`config.followup_wal_cap_bytes`, `const.snc.kMaxEmitArgs`, `const.session.kSessionCreateOp`,
`const.gauges.kPublishNs`, `contract.shard.gauges.publish-interval`, `time.gauges.read` and `time.admin_loop.run`.

## The C++ corrections of Stage 4 (2026-12-30 and 31)

- 2026-12-30 19:32:43 UTC: cody chose "Yes to both" on a card that asked "Merge PR 900, and make C++ refuse a standby
  without a data directory?". The second is PR 903.
- 22:26:57 UTC: cody chose "Merge PR 903".
- 22:58:01 UTC: cody chose "Yes, both refuse" on a card that asked "Make both servers refuse a primary that names a standby
  it cannot use?". That is `--replica-of` without a data directory or with an empty host (PR 907).
- 2026-12-31 00:13:16 UTC: cody chose "Merge PR 907" on a card that asked "Merge PR 907, the C++ correction for writes
  confirmed too early?". The card said: "C++ no longer confirms a write before the standby's copy is checked, and both
  servers refuse a standby they cannot use."

## Five more C++ defects that Rust does not have (2026-12-31)

03:50:40 UTC: cody chose "Yes, correct all five in C++" on a card that asked "Correct five small defects in the C++
server, the way Rust already does?". The five are D-19, D-20, D-22, D-23 and D-25 of the table in `rust/README.md`; both
reviewers had said yes to each. They are one pull request (PR 916), with a test for each, both reviews and cody's merge
tap.
- 07:11:57 UTC: cody chose "Merge PR 916" on a card that asked "Merge PR 916, the five C++ corrections you approved?".
- 17:01:50 UTC: cody chose "Yes, correct and merge PR 921" on a card that asked "Correct the last three small C++ defects
  and merge PR 921?". These are D-26, D-27 and D-28; both reviewers had said yes to each. The card said: "PR 921 goes to
  main right after 911 and 913. Both servers then treat a returning standby, and a restart by mistake, the same way."

## Stage 4 accepted (2026-12-31)

20:53:24 UTC: cody chose "Accept all, start Stage 5 design" on a card that asked "Accept Rust Stage 4, merge PR 927, and
start the Stage 5 design?". The card said: "Stage 4 is accepted with its named open points, PR 927 merges, and I write
the design for clusters and moving data. No Stage 5 code yet." So, as `docs/RUST_STAGE4_RESULT.md` recommends them:

- S4-6: Stage 4 is accepted with the open rows of its section 3.
- S4-7: the go for the design of Stage 5, and only for that.

## The Stage 5 design accepted (2027-01-01)

02:41:38 UTC: cody chose "Accept all, start Stage 5" on a card that asked "Accept the Stage 5 design, merge PR 933, and
start building it?". The card said: "PR 933 merges. Six Rust parts get built, each merging once Codex and Duet approve,
without a card. C++ gets the double-credit correction as its own PR, merged on your tap." So, as
`docs/RUST_STAGE5_DESIGN.md` section 9 recommends them, S5-1 to S5-4 are accepted and S5-5 waits. Not covered: R640 runs,
Rust as the default, and any other change in C++.

## Two more corrections in C++ (2027-01-01)

14:09:26 UTC: cody chose "Yes, correct both in C++" on a card that asked "Correct two more C++ faults that the Rust work
uncovered?". The card said: "I build one C++ PR for both. It gets Codex and Duet reviews, and it merges only on your tap."
They are D-30 (AFR-R-69) and D-32 (AFR-R-68) of `rust/README.md`; Codex and Duet had said yes to both before.

00:04:32 UTC on 2027-01-02: cody chose "Yes, merge PR 952 once green" on a card that asked "Merge PR 952, the two C++
corrections, once its checks are green?". It merged as `d15173f7`, 21 of 21 green.

## Stage 5 accepted, and the plan for the default engine (2027-01-02)

04:20:14 UTC: cody chose "Accept all, start the plan" on a card that asked "Accept Rust Stage 5, merge PR 956, and plan
making Rust the default?". The card said: "Stage 5 closes, PR 956 merges once Duet approves its last edits, and I write a
plan for the switch. No switch and no R640 run without a new yes." So, as `docs/RUST_STAGE5_RESULT.md` recommends them:

- S5-8: Stage 5 is accepted with the open rows of its section 7.
- S5-9: the preparation of RB-7, as a plan. Codex and Duet had said yes to both.

04:42:33 UTC: cody chose "Accept all, start the tests" on a card that asked "Accept the plan for making Rust the default,
and start its tests?". The card said: "PR 960 merges. I build the tests and a Rust snc_ctl on hosted machines, merging once
Codex and Duet approve. The R640 visit and the switch stay separate questions." So RD-1 to RD-6 of
`docs/RUST_DEFAULT_PLAN.md` are accepted, as it recommends them. Not covered: any R640 run, the switch, and changes in C++.
