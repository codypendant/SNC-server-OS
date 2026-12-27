#!/bin/sh
# cost.sh PROTOTYPE_BUILD: ops/s, every request forwarded, 0% or 10% transfers (transfers are never batched).
# SNC_ORDER: 0 = main's order, 1 = flush before a direct send, 2 = flush only if the batch holds the same target.
for rep in 1 2 3 4 5; do for x in 0 10; do for m in 0 1 2 nobatch; do
  [ $m = nobatch ] && f=--no-batch o=0 || f= o=$m
  echo "rep $rep transfers $x% mode $m $(SNC_ORDER=$o "$1/snc_bench" --shards 4 --objects 200000 --seconds 1.5 \
    --remote 100 --reads 50 --transfer $x --depth 128 $f 2>/dev/null | awk '/ops\/s /{print $2}')"
done; done; done
