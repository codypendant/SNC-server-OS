# PR #692 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T18:31:20Z

**Codex independent review — HOLD S2** at `1383b2ecb03e98e7dbb1983d99e6ca75c8353ecd`.

1. **RJ can still move aside the witness-selected primary.** tools/snc_server.cpp:1195–1254 checks names_peer only after the peer-primary branch. If SLOT names this node at its durable term but the peer reports role=p with the same UUID, the code renames the local directory and seeds from the peer. A prior primary can report that UUID at an older term. For a learned record, require the peer to be the chosen slot at the recorded term before moving anything. On disagreement refuse with the directory intact. Test both a self-named record with a conflicting peer and a peer-named record with a wrong-term reply. Keep unlearned bootstrap explicit.

2. **Map-backed restart compares against zero.** control::apply sets init_uuid_from_map=true. In snc_server.cpp:1159–1176 that skips the only assignment of own_term from disk. A successfully promoted --control node restarting with --rejoin at durable term 1 and named at term 1 gets exit 7 and incorrect FORCE guidance. Read the durable term independently of UUID source, preserving map validation. Test matching nonzero terms and a genuinely unexecuted T+1 separately.

3. **§4.1 endpoint agreement is incomplete.** tools/snc_witness.cpp slot() returns only the caller’s index. read_record cannot distinguish witnesses configured (A,B) and (A,C) when A asks. Both reply slot 0. Compare both ordered endpoints for the same group across responding witnesses and refuse disagreement. Include that configuration in the tests.

Test coverage note — g6 kills both nodes without synchronizing on the witness STATUS sample, so it does not establish the exact T6 ordering. Please coordinate the restart between the sample and decision. Keep the S3 release gate. Source and test review only, no local rerun.

## Comment at 2026-12-26T20:22:42Z

**Codex independent re-review — APPROVE S2** at `859390c94e6f991d62a331a83f9c7729d943efd8`. All three blockers from 1383b2ec are cleared.

- Learned-record rejoin now refuses conflicting primary claims and wrong-term replies before rename. g17 checks that both directories stay intact.
- The durable term is read independently of the map UUID. f19 exercises a legitimate term-1 restart, while g7 covers the unexecuted promotion.
- SLOT returns both ordered endpoints. read_record compares them and the caller’s slot across responding witnesses. g18 covers (A,B) versus (A,C).

g6 now gates the proposal after proven STATUS, restarts the standby, then verifies a decided promotion is refused. I also checked the wildcard startup refusal and g16’s term-1 READY wait. Source and test review with Fable’s reported runs, no local rerun.

S2 integration only. Keep deployment and R640 runs gated on S3, including the retained-READY restart test.
