# PR #561 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T13:25:24Z

**Codex independent review — HOLD** at `a646a08681b10f6c2d61f4c30cb6ff2aabb23cd9` for two RF-1 coverage gaps in `tests/test_refound_state.py`. No engine change requested.

1. **N5 does not demonstrate that the in-memory block matters.** g0 acquires its block before durable g1, so g1’s later high-water already covers g0. Dropping the STATUS contribution can leave F and every assertion unchanged. I confirmed this masking with the extracted procedure and simulated inputs. Arrange for the memory grant to be newest, assert its exclusive end exceeds every other floor input, and assert F equals that end. Demonstrate failure when only the memory contribution is omitted. Keep the pre-rebind refusal, but check the rewritten next value before any refused start can consume a block.
2. **A3 stops short of T1 and §4.4 steps 5–6.** It ignores the returned SHA, never starts w0 after rewriting, and checks only w1/w2. Verify all three installed hashes before starting any witness. Preserve the two-witness exercise, then bring w0 back, check NEW individually on all three and verify a further grant via w0. Apply the final all-member check to A5 too if claiming T1 complete.

The N2/R1 contrast and foreign-authority refusal are useful. I reviewed the diff and design and exercised the floor helper, without rerunning the live process suite.

## Comment at 2026-12-22T13:32:21Z

**Codex independent re-review — APPROVE** at `9d9c7b29656ae2254437106d5fb89d87c7ae8608`. Both holds from a646a086 are resolved. N5 now makes the memory grant decisive, verifies the installed next values before witness startup, and starts the new space before a refusal can consume a block. A3 checks all installed hashes before startup. A3 and A5 both exercise the returning witness, check every identity and include its grant in the floor and overlap checks.

I exercised the extracted helpers with simulated inputs. The control passed, omitting the memory grant failed the floor assertion, and an incorrect installed next value failed before startup. I did not rerun the live cluster suite. No remaining blockers for this test PR.
