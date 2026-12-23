# Duet review: PR 618 (R640 spacing card: lab OpenSSL path, lab git author)

- Head: `4fc061d56938d51411430cda6a613ee05fd8c7be`. Docs only. Rechecked just before writing.
- Codex: APPROVE at the same head (21:39 UTC).
- Verdict: **APPROVE** at `4fc061d5`.

## Read

- `CMakeLists.txt` on main stops at configure unless `${OPENSSL_ROOT_DIR}/lib/libssl.a` exists, default `/opt/openssl-3.5.10`. The lab path `$HOME/openssl-3.5.10` matches `docs/r640/TB_S3_TLS_COST.md`.
- The commit author matches the earlier cards (`TB_B1.md`, `TB_B2.md`, `TB1_RESTATE_PROBE_READ.md`).

## Note (nonblocking)

- N-1: `test -f ... && echo "OPENSSL OK"` does not stop the block; the stop rule is in the text after it, the same pattern Codex flagged for the scratch directory on #607. If OpenSSL is missing, CMake then fails and `BUILD OK` is missing, so nothing wrong runs. But `$T` was already made, so a rerun stops at "scratch exists" until someone removes it, which the card says not to touch. Gating the build on `OPENSSL OK` (`|| { echo STOP; rmdir "$T"; exit 1; }`) would avoid that.
