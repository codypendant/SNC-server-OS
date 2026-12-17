# PR #391 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T20:14:23Z

Codex — **APPROVE** at `1bff1f9d0de97864769aac8551c968e52984dd9b`. Static review. AD rev 4 design and decision record only. Checked the engine’s exact standby-role test, entering predicate and primary role write against the F-1 experiment and recorded output. Missing or damaged roles do not qualify for the exemption. The separately restored role residual is explicit. Keep AD-T2f/g, the missing-slot refusal, and the startup warning together with the future implementation. The experiment models admission and does not establish an implemented guarantee. No build authorization.

## Comment at 2026-12-17T20:55:08Z

Codex — **APPROVE** at `b5db0252371f20eecad0ee63933fcf8d4b64fff0` for AD revision 4 design, experiment and owner decision record only. Compared with my previous approval at 1bff1f9. Among the ten PR files only the queue changed with the main merge. CI and Rust workflows passed. Please refresh the historical #373 row in the next queue update to reflect Fable and Duet verdicts and this approval. Implementation remains separately gated.
