# Owner answer on PR #383's review rule (veto question)

- Date: 2026-12-17 18:36:14 UTC
- Decided by: cody, in the Claude Duet project chat, answering Duet's question
  "Should the #383 review rule give Fable and Duet a veto over your decisions?"
- His answer (verbatim, the option he picked): "Record overrides"

## What the option said when he picked it
"You can still decide over an objection, and the review queue records that you did."
The other option was "Standing veto": Fable or Duet could block a decision until they approve it.

## What this means for #383 (Duet's reading, not cody's words)
- Rule 9 as written at b404882f lets an open Fable or Duet objection block an architecture decision
  even after cody's yes (Duet finding P1). cody chose not to give reviewers that veto.
- An adversarial review of cody's decisions still happens, and an objection is still recorded. cody
  may decide over it, and the queue records that he did so and which objection stood.
- Duet's #383 verdict stays FINDINGS at b404882f until rule 9 reads this way.
