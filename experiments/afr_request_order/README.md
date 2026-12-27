# AFR-R-04 and AFR-R-57: request order between shards (reproduction)

Evidence for `docs/AFR_REQUEST_ORDER_DESIGN.md`, run at `f756aeb`.

- `run.sh BUILD_DIR`: `order_tcp.py` (real `snc_server`) and `order_inproc.cpp` (engine in process), three times.
  Needs `snc_server`, `snc_witness` and `snc_ctl` built. Output: `output_main.txt`.
- `prototype.patch`: throwaway fix, not proposed for merge. `SNC_ORDER` picks the rule: 0 main's order, 1 flush before
  a direct send (the proposal), 2 flush only for the same target. The AFR-R-57 change is on in all three.
  Output of one run each: `output_prototype_1.txt`, `output_prototype_2.txt`.
- `cost.py BASE_BUILD NEW_BUILD [REPS]`: throughput of two builds, for the fix itself. Output: `output_cost_fix.txt`.
- `cost.sh PROTOTYPE_BUILD`: throughput of each rule. Output: `output_cost.txt`.

The three-shard cases at the end of `order_inproc.cpp` answer the first review. The first revision of the prototype,
which fails them, is `prototype.patch` at commit `d46956dc`; `output_prototype_rev1_cases.txt` is its output.
