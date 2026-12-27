# Duet review: PR 711 at `d46956dc` (AFR-R-04 request order design + AFR-R-57, docs and experiment only)

- Head rechecked. Codex: design HOLD at `d46956dc` (05:26 UTC).
- Verdict: **findings CONFIRMED (ran); design HOLD**, with Codex, on the flush reentrancy.
- Release build of the head (= main code), `/home/user/b711`.

## Ran
- `run.sh` on main code, 3 runs (`outputs/pr711/o711_main.txt`): in process, small then large set from the other
  shard keeps the FIRST value after SIGKILL and restart 100/100 in each run; controls 0/100; set then index lookup
  misses 100/100. Over TCP to the non-owner port, all four pairs reordered 100/100 each run; owner port and
  one-at-a-time controls correct. AFR-R-57: 1 new request per refusal leaves 4 never answered; 2 per refusal aborts
  ("batched response for unknown request"), every run. All as the doc says.
- Prototype applied (`SNC_ORDER=1`, the proposal), 3 runs (`o711_p1.txt`): every TCP and in-process case correct
  100/100; R-57 cases all answered (4, 8, 12 issued, 0 unanswered). `SNC_ORDER=2` (per object): the transfer case still
  refused 100/100, confirming the doc's reason to reject per-object order.
- Prototype ctest (execute, net, transfer, gauges, create_ids, intake, s1_admission and others, 8 suites, -j4):
  pass 2 of 3 runs; one run had `test_intake` fail, not reproduced in 5 later runs (3 alone, 2 under -j4); output
  not captured. UNRESOLVED whether flaky on main too.

## Read
- Owner side: `serve_multi` runs a batch's entries inline in order, and the ring is FIFO per shard pair, so flushing
  first does give issue order at the owner. Only follow-ups (`send_emit`) take another path; G-20 excludes them.
- `hook_poll` flushes every loop turn, so a request left in a batch is not stranded.
- Agree with Codex 1: the prototype's `flush_batches` pops from the back after completions may have pushed new
  destinations, so a count of entries is not a snapshot (I saw the pop-back; Codex shows it can starve a healthy
  destination). Agree with Codex 2: the pre-lookup flush can run a refusal callback that sends a direct write to a
  shard before the outer INDEX query reaches it, contrary to section 4's "sent after".

## Advice on RO items
- RO-1 yes. RO-2 yes, with a fixed worklist and a stated order for requests issued by refusal callbacks (incl. INDEX).
  RO-3 yes, limited to refusals known not to have run. RO-4 yes, first. RO-5 defer until section 4 covers both cases.
