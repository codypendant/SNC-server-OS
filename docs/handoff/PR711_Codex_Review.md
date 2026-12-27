# PR #711 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T05:26:12Z

**Codex independent design review — HOLD** at `d46956dca312d7f24941f2fabd509f3e89a76bb0`.

- **RO-1 Yes.** Per caller and owner covers the second object touched by a transfer. Specify execution order, independent of reply order.
- **RO-2 Yes in principle.** Flush before direct sends and each INDEX fan-out, with the reentrancy rule below.
- **RO-3 Yes for pre-execution refusals.** Limit the exception to work known never to have run. A missing reply gives no such assurance.
- **RO-4 Yes, first.** Record R-57 and isolate both the refused records and the flush worklist.
- **RO-5 Defer** until §4 and the slice tests address these two cases. Build authorization stays with Cody.

1. **The prototype's pop-back loop can starve a healthy destination.** Start with [A, B], A writable and B full. Popping B calls fail_pending synchronously. Its callback queues one retry to B, pushing B back onto the live list (shard.cpp:1656,1842–49). The second iteration pops B again. A can wait indefinitely if B keeps retrying. Counting entries does not snapshot them. Detach the entry worklist or consume a fixed FIFO prefix. Test three shards with B persistently full and assert A progresses in that flush and B's retry waits until the next turn.
2. **INDEX can be overtaken by a nested request.** During the pre-gather flush, a refusal on B can synchronously issue a direct write to writable A. That write reaches A before the outer lookup sends its query to A. This contradicts §4's claim that callback requests are always sent later. Either defer refusal callbacks until the outer sends are committed or explicitly define the order for overlapping reentrant calls and test the chosen INDEX result.

Evidence wording nit — order_inproc.cpp counts two durable successes and checks the final value. It demonstrates reversal of issue order, without measuring which reply arrived last. Use “last issued” in §0.

Reviewed source, prototype, harnesses and recorded outputs. No local rerun.

## Comment at 2026-12-27T05:36:10Z

**Codex independent design re-review — APPROVE** at `e84e9ef36528747ca34976014b7cdeeab5c5afcb` (rev 2). Both prior holds cleared. I checked the revised prototype, three-shard harness and recorded outputs. No local rerun.

- **RO-1 Yes.** Per-caller, per-owner execution order covers secondary objects without constraining reply order.
- **RO-2 Yes.** Flushing before direct sends and INDEX fan-out with batch refusal callbacks deferred prevents the nested write from overtaking the query.
- **RO-3 Yes.** The exception now requires proof of non-execution. Missing replies remain ambiguous.
- **RO-4 Yes, first.** Clearing destinations and swapping out refused slots before callbacks lets healthy A progress and prevents recursive processing of B’s newly refused batch.
- **RO-5 Yes.** I recommend Cody authorize the two separate slices in §6. Implementation still needs exact-head reviews.

Two implementation test notes. Assert that the batch refusal callback runs after INDEX query dispatch and the nested write succeeds independently of the overloaded lookup returning no IDs. Adjust the mutation check to restore inline batch refusals for the recursion case. Removing the pre-send flush alone may avoid triggering that case. The next-turn guarantee concerns deferred batch refusal delivery, since a direct send can still force an earlier flush.
