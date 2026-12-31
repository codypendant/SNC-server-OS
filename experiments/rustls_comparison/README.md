# rustls against OpenSSL (RB-6)

Run 2026-12-30 on the 4-CPU development VM, against the limits set beforehand in `docs/RUST_STAGE4_DESIGN.md` section 6.
Everything here is FACT-RUN unless it says otherwise. **rustls passes every line.**

rustls 0.23.49 stood behind the C++ engine's own `tls.h` (`shim/`, `tls_cpp.patch`), so the same servers, clients and
tests ran on either library and in both mixes.

| Check | Limit | aws-lc-rs | ring |
|---|---|---|---|
| Works with the OpenSSL side in both directions (`test_port_auth*.py`, each program built with the other library) | all | all | all |
| Refusals of `test_port_auth*.py` A1 to A8, B1 to B6, C1 to C5 | all, no crash | all | all |
| Durable deposits, TLS against plain (median of 5) | at most 10% lost | 1.4% lost | 1.0% lost |
| p99 of the same | at most 10% more | 9% less | 16% less |
| CPU per handshake, both ends (5 x 1,500) | at most 1.5 times OpenSSL's 1.89 ms | 0.84 ms (0.44) | 2.07 ms (1.10) |
| Tools to build | fewer wins | a C compiler | a C compiler |

OpenSSL in the same throughput run: 7.6% lost, the same p99. The rounds differ by up to 40% on this VM
(`output_throughput.txt`), so the small differences say nothing; the run says that none is near the limit.

**Provider: aws-lc-rs.** The tools are a tie. rustls marks its own ring provider as deprecated, as it has no post-quantum key
exchange (READ, 0.23.49); aws-lc-rs has the hybrid one that our OpenSSL 3.5 offers. It takes 46 s to build once, ring 20 s.

What the engine must do, found on the way:

1. Read one TLS record at a time, or ask the library for what it holds: a second record read ahead is invisible to `epoll`.
2. Send nothing to a client whose first byte is not 22. OpenSSL closes silently there; rustls would answer with an alert.

Not tried: a mix on several machines, and the R640. Over TCP the handshake program stopped now and then on this VM's kernel with sent bytes that never arrived, with
every library, so `handshake.cpp` uses socket pairs.

## With the Rust engine itself (2026-12-31)

Durable deposits on one node with 2 shards, 64 requests under way, the C++ `net_bench` with OpenSSL as the client on every
line, arms in turns of 3 s on the same VM.

| Engine | Deposits/s, plain | with TLS | Lost | p99, plain | with TLS |
|---|---|---|---|---|---|
| Rust (median of 14) | 96,008 | 91,391 | 4.8% | 3.9 ms | 3.6 ms |
| C++ (median of 5) | 79,235 | 75,593 | 4.6% | 5.6 ms | 5.5 ms |

Both stay within the limit of 10%. The rounds of one arm differ by up to 25%.
