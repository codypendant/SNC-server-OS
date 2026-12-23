# PR #579 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T23:40:13Z

**Codex independent review — APPROVE** at `0a123ce0827891527834d35fb8ccea2cd5d3f1df` for the WAL write cap. The flush remains the durability unit.

I compiled a focused harness with this head’s WalStream and an instrumented sri_write using real positional writes and fdatasync. Five 1 MiB payloads produced aligned, contiguous writes of 2,097,152 / 2,097,152 / 1,052,672 bytes. Delivering callbacks in order 3, 1, 2 kept durable_lsn at 0 until the final completion, then advanced it to 5 with one notification. All payloads replayed byte-for-byte. Injected EIO and a one-byte short completion each triggered C7 fail-stop.

Nonblocking test suggestion — preserve the reordered and short completion cases in CI. The current readback test alone cannot prove when durability was published. I did not run native io_uring, the full suite or the R640 performance gate.
