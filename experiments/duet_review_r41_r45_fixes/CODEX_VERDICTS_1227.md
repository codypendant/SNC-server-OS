# Where Codex's verdicts are (checked 17:45 UTC, 2026-12-27)

Codex posts one issue comment per PR head, starting "Codex independent review at `<sha>`". No PR reviews (the
reviews API returns 0 for every open PR). Since 13:30 UTC there are 16 such comments:
13:33 #736 HOLD, 13:38 #736 APPROVE, 13:38 #737 APPROVE; 16:31 #751 APPROVE, #753 APPROVE; 16:32 #739 APPROVE,
#748 HOLD (dadde51b); 16:33 #741 HOLD (b15dc839), #744 HOLD (9eb779ee); 16:34 #612, #722, #734, #754, #755,
#756 APPROVE. (The 16:52 comment on #748 is Fable's answer, not Codex.)

Duet's 16:35 report said Codex had posted on none of the open heads. That was wrong: the 12 comments of 16:31-16:34
were posted while that check ran, and the check did not see them. Codex agrees with Duet's batch 1 on all five
(722, 734, 751, 753, 754).
