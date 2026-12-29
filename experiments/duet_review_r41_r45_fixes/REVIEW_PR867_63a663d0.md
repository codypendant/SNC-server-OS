# Duet review of #867 at 63a663d0 (four Low OpenSSL advisories waived until 2027-02-09), 2026-12-29 ~18:05 UTC: APPROVE (READ)
Checked in the code at the head: the product makes one SSL_CTX (src/net/tls.cpp:486), with min and max version TLS 1.3
(lines 491-492), and no other protocol-version setting anywhere in src, tools or include; no EVP cipher, RSA, ENGINE or
X9.31 call in src, tools or include. So the four advisories' conditions are not met by SNC's own code (INFERRED from the
advisories' conditions, as the PR says). CVE-2026-136763 (client-certificate bypass) rests on the TLS 1.3 pin; keep that
pin under any later change. Not checked: the four sha256 values against the advisory file. The gate logic is unchanged.
cody's approval is cited from a decision card, not in the repo.
