# Duet review: PR 663 at `f98c77c9` (AFR-R-53 doc: object count checked after delivery; docs only)

- Head `f98c77c9eaee54f197b06104789701b25792d460`, rechecked. Codex: no verdict when written.
- Verdict: **APPROVE** at `f98c77c9` (read).
- Checked against main's `scan_part`: size and XXH3-64 are compared before the record loop; the count is compared after it (`return n == p.objects`). The three callers on main refuse on false: `engine.cpp:1359` and `:1423` with `storage_fatal`, `storage.cpp:1529` with a throw. The new sentence says exactly that.
