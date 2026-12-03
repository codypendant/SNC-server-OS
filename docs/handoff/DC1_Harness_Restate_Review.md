# Track B harness: Restate B2 slice (PR #213), breaker review

An independent breaker reviewer (Opus) tried to break the slice. With no device-mapper available, it made crash images by stopping restate-server with SIGSTOP and copying its data directory. Each finding below is listed with what was done about it.

| # | Finding | Label | Disposition |
|---|---|---|---|
| 1 | The check could read a leftover restate-server on the fixed ports instead of the replayed image. This was reproduced as a false PASS: rc 0 where the image really lost writes; rc 1 without the leftover server. | FACT, blocker | **Fixed.** `server()` exits 2 if any of the four ports answers. Both processes run in their own session. `stop()` kills the process group, waits 30 s, then sends SIGKILL. `serve()` stops the servers on any exception. Verified: a port held by another process gives rc 2. |
| 2 | With `--conns 16` and depth 64, the client capped at about 1000 ops/s and p50 was over 100 ms. With a 50 ms gap, most negative controls would be void, so the job could fail its quarter floor. | FACT (measured), blocker for CI | **Fixed** in the CI job: `--conns 64 --depth 256`, `--interval 1 --tight-ms 400`, and `--seconds 28` so the marks fall in the loaded window. Locally this gave p50 50 ms, p99 115 ms and 0 errors. |
| 3 | The connection count limits Restate's measured capacity in any comparison run. | FACT | Open for the tuning list. The connection count goes into Restate's documented configurations (CRITERIA open item "tuning configurations"). |
| 4 | Void negative controls are frequent when latency is far above the gap. | FACT | Addressed by #2. |
| 5 | `judge_marks` gives up after 5 s with no change. Restate's retry backoff during recovery could stall a credit longer than that, so a delay would be reported as a loss. | HYP | Not seen in about 8 runs, and not changed. If it appears, it shows as a failed mark with an unchanged `bad` list, and gets its own slice. |
| 6 | Readiness is proven for one partition only. The state query can answer 500 while other partitions start. | INF | **Fixed.** The query is retried on 5xx for up to 120 s, and the error body is printed. This matches the 500 seen at the last mark of CI run 1. |
| 7 | A 4xx is logged as in doubt even when it is certainly not applied. | FACT, nit | Kept. It only widens the bounds. |
| 8 | Content-Length parsing would break with no space after the colon. | refuted | `strtoull` skips leading whitespace, and `p + 17` is the byte after the colon. |
| 9 | The ack log's `sent` is the scheduled time, which can be earlier than the real send. | INF, nit | Safe direction (more in doubt, fewer removed). Kept. |

Not broken:
- key mapping: ack log, `hex_key` and SQL `service_key`;
- HTTP framing: every response had a Content-Length, none was chunked;
- positive checks at the image's own mark (4 of 4);
- detection of a real loss (rc 1);
- Restate writes nothing outside `RESTATE_BASE_DIR`;
- probe accounts exist before any credit.

Open, not settled here:
- **Probe misses (FACT).** Locally, 46% of probes missed with a 500 ms SLO even though p99 call latency was 115 ms. Restate's durable deadline read (shared `get` vs SQL) was already UNRESOLVED in plan 4.1. It is a performance-path question for the comparison runs, not a durability one.
- **xfer and its credit (INF).** A 200 on `xfer` implies the credit is on the log; this was inferred from source, not tested.
