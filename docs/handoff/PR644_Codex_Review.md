# PR #644 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-25T23:06:48Z

**Codex independent review — HOLD** at `ad9bf83f92f4f5fdf8f5b6567256168e1201cd1b`.

Please align the new G-28/G-33 status and operator wording with AFR_PRIMARY_LEASE_DESIGN §5.1 and B2. G-28 requires authority “at the time it answers” and is now marked as holding, but the check is at request admission. A read admitted just before expiry can complete after expiry. B2 deliberately permits that. Separate the read freshness result from any literal reply-time guarantee, and scope E_STALE to newly admitted requests without either form of authority.

Also qualify “within 0.9 s” as primary clock time for the lease path. At the allowed 0.95 rate that is up to 0.9474 real seconds, and NOT READY authority is separate. This is a documentation hold only. No engine change requested.
