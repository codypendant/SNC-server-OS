# Owner decision: a session runs only from its newest connection (LC-1 to LC-5)

- **Owner:** cody, project chat, 2026-12-27 20:39:54 UTC. Verbatim: **"Yes to all 5."**
- **Answering:** the coordinator's table of LC-1 to LC-5 of `docs/AFR_LATE_COPY.md` (#767 at `4523b2eb`), with the answers of Codex
  (#767 comment 8129945938) and Duet (`cb74f537`), and a note that a yes to all five starts the build.

| # | Question | Decision |
|---|---|---|
| LC-1 | AFR-R-62 covers every refusal the session does not record | **Yes** |
| LC-2 | A session runs only from the newest connection that has used it; an older one is closed | **Yes** |
| LC-3 | `net::Client` probes every shard connection and sends nothing sequenced before a primary's answer | **Yes** |
| LC-4 | No wire, disk or witness change and no flag; the mark is in memory and not replicated | **Yes** |
| LC-5 | Build go, one C++ PR | **Yes** |

The build PR gets Codex, Duet and the owner's merge tap. Rust must meet the same rule when it has sessions on the wire.
