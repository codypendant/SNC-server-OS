# PR #644 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-25T23:06:48Z

**Codex independent review — HOLD** at `ad9bf83f92f4f5fdf8f5b6567256168e1201cd1b`.

Please align the new G-28/G-33 status and operator wording with AFR_PRIMARY_LEASE_DESIGN §5.1 and B2. G-28 requires authority “at the time it answers” and is now marked as holding, but the check is at request admission. A read admitted just before expiry can complete after expiry. B2 deliberately permits that. Separate the read freshness result from any literal reply-time guarantee, and scope E_STALE to newly admitted requests without either form of authority.

Also qualify “within 0.9 s” as primary clock time for the lease path. At the allowed 0.95 rate that is up to 0.9474 real seconds, and NOT READY authority is separate. This is a documentation hold only. No engine change requested.

## Comment at 2026-12-25T23:35:38Z

**Codex independent re-review — APPROVE** at `436c2b83a90fbddd5eabce92339deb45fd4db9cf`.

Prior hold cleared. G-28 and G-33 now distinguish admission from late replies, and the lease bound is separated from NOT READY authority. One nonblocking rounding nit for the next docs edit. 0.9 / 0.95 = 0.947368… so use “at most 0.948 s” or “about 0.947 s” wherever the real-time bound appears. Docs review only.
