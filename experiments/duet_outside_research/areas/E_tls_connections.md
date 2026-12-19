# Area E: TLS, authenticated ports, connection handling and overload

Worker report, 2026-12-19. Repo read at `c3fd023` (read-only clone). Nothing in the repo was changed.

Read levels: READ = I fetched the source and read the relevant part. PARTIAL = only part of it was
readable. SNIPPET-ONLY = search result only, unverified. "UNVERIFIED RECALL" = from my own background
knowledge, not confirmed at a source in this run.

Application labels: CONFIRMED = the source itself says the technique addresses that class of problem.
HYPOTHESIS = my inference that it transfers to SNC. UNRESOLVED = open.

No page tried to give me instructions. One site (sources.debian.org) showed a bot check; I left it
untouched and did not read that page.

## What SNC already has (not repeated below)

From `PORT_AUTHENTICATION_DESIGN.md` sections 4, 14, 18, 19, `TLS_RESUMPTION_PROPOSAL.md` section 5 and
`SNC_GUARANTEES.md` AFR-R-42: etcd peer TLS and allowed-CN, FoundationDB `tls_verify_peers` (as a rule
set), MongoDB keyfile and x.509, CockroachDB node and client certificates, Redis TLS, PostgreSQL SCRAM
channel binding, `authentication_timeout` and reserved connections, SPIFFE one-URI-SAN, RFC 9257, RFC 9525,
kTLS as a later lever, OpenSSH `MaxStartups` and `PerSourceMaxStartups`, nginx `limit_conn`, Kubernetes
APF, nftables meters, Go's re-verification of client chains on resumption. Kept connections on the move
path are merged (#419). The leads below add to these.

---

## Lead 1. A production mTLS check that silently did not run on resumed sessions (Cloudflare, 2023)

1. **SNC problem.** `TLS_RESUMPTION_PROPOSAL.md` rule 5: "A resumed handshake runs no verify callback, so
   both sides re-run the full-handshake identity check on the certificate the session carries". Also the
   review finding that a dialer must check role and cluster, not only the CA.
2. **What the source says.** Cloudflare's revocation check for client certificates read the certificate
   chain from per-connection state. On a full handshake the chain was stored; on a resumed session "the
   code to store the client certificate chain in application data did not run", leaving "an empty
   certificate chain", so a revoked certificate got 403 on a full handshake and 200 on a resumed one.
   First mitigation: resumption disabled for all mTLS connections. Final fix: stop depending on
   connection state filled only by the full-handshake path; read the leaf certificate through a call that
   returns it in both cases. Found 2022-12-16, fixed 2023-01-18.
3. **URL.** https://blog.cloudflare.com/mtls-client-certificate-revocation-vulnerability-with-tls-session-resumption
4. **How it could apply.** It is direct evidence for rule 5 and for one specific test shape: every
   identity refusal case in the TLS suite (other cluster, wrong role for the port, wrong member name,
   expired, wrong ALPN channel) run twice, once on a full handshake and once on a resumed one, with the
   resumed run required to produce the same refusal. It also argues for one identity-check function called
   from both paths, rather than a verify callback plus a separate resumed-path check.
5. **Label.** CONFIRMED for the failure class (the post describes exactly an identity/authorization check
   skipped on resumption). The test shape is HYPOTHESIS (my proposal).
6. **Read level.** READ. Note: the "lessons" are my inference; the post has no lessons section.

## Lead 2. OpenSSL's own hook for accepting or refusing a ticket, with application data inside it

1. **SNC problem.** Resumption proposal sections 2, 3 and 7: stale identity after rotation or expiry,
   ticket reuse across roles or ALPN channels, "a ticket offered to a different process at the same
   address", and the open question of whether to re-verify on resumption.
2. **What the source says.** `SSL_CTX_set_session_ticket_cb` installs two server-side callbacks. The
   generate callback runs when a ticket is about to be created and may attach application data with
   `SSL_SESSION_set1_ticket_appdata()`. The decrypt callback runs after the server tries to decrypt a
   presented ticket, "even if ticket decryption fails", and returns one of: ABORT, IGNORE (do not use the
   ticket, no new one), IGNORE_RENEW, USE, USE_RENEW. The page warns that in TLS 1.3 a client may send
   several tickets, so ABORT on one is to be used with care. "In TLSv1.3 the default behaviour is to
   always issue a new ticket on resumption."
3. **URL.** https://manpages.debian.org/testing/libssl-doc/SSL_CTX_set_session_ticket_cb.3ssl.en.html
   (OpenSSL's own page at docs.openssl.org did not render its body for me; this is the same man page as
   packaged by Debian.) OpenSSL licence: Apache-2.0 (UNVERIFIED RECALL).
4. **How it could apply.** If resumption is ever adopted, the server could stamp each ticket with what
   the identity decision depended on (ALPN channel, the role admitted, the peer's URI name, the
   certificate's not-after time) and, in the decrypt callback, return IGNORE when any of it no longer
   holds. IGNORE falls back to a full handshake instead of failing the connection, which is a softer
   failure than the proposal's "closes the connection as a refused handshake". This would sit beside, not
   replace, the re-check on the stored peer certificate.
5. **Label.** CONFIRMED that the hook exists and does this (the man page). HYPOTHESIS that it is the
   right place for SNC's check; I did not test whether the stored peer certificate is reachable inside the
   decrypt callback in OpenSSL 3.5 (the page says the session is "not yet attached to the SSL object").
6. **Read level.** READ.

Related, same problem: **s2n-tls's ticket-key model** (READ,
https://aws.github.io/s2n-tls/usage-guide/ch11-resumption.html). Each ticket key has an
encrypt-and-decrypt period and then a decrypt-only period; the guide recommends adding a new key at half
of the previous key's encrypt-decrypt lifetime; TLS 1.3 has a separate "keying material lifetime" that caps
how long a chain of resumptions may go before a full handshake is forced. SNC's proposal uses one key per
process life and a 300 s ticket lifetime, which is simpler; the s2n point that transfers is the cap on
resumption chains (HYPOTHESIS: SNC's rule 2 "use each ticket once" plus always-reissue could otherwise
chain resumptions for the whole process life without a full handshake; I did not check whether OpenSSL
caps this). The s2n page does not say how client certificates behave on resumption.

## Lead 3. FoundationDB's TLS handshake machinery, read in source

1. **SNC problem.** S3 finding M4 (handshake thread took a shard's CPU under a ClientHello flood;
   mitigated, not closed), the single handshake thread, the pending-handshake pools, and AFR-R-42 H1.
2. **What the source says** (`flow/Knobs.cpp` and `flow/Net2.cpp` on `main`, fetched today):
   - Handshakes can run in three places: non-blocking worker threads that each drive many handshakes "so
     a slow peer never ties up a thread and the network thread never runs handshakes"; a blocking pool,
     one handshake per thread; or the network thread, where "the handshake's crypto then runs ahead of all
     other tasks". Knobs: `TLS_SERVER_HANDSHAKE_THREADS` 64, `TLS_CLIENT_HANDSHAKE_THREADS` 0,
     `DISABLE_MAINTHREAD_TLS_HANDSHAKE` false, `TLS_HANDSHAKE_NONBLOCKING_WORKERS` false.
   - A lock bounds concurrent handshakes (`TLS_HANDSHAKE_LIMIT` 1000), taken at a configurable task
     priority (`TLS_HANDSHAKE_FLOWLOCK_PRIORITY`).
   - A per-peer throttle: after a failed handshake the peer's IP is recorded with a deadline
     (`TLS_SERVER_CONNECTION_THROTTLE_TIMEOUT` 9.0 s, client side 11.0 s); while it is throttled and its
     failures have reached `..._THROTTLE_ATTEMPTS` (1), a new connection from that IP is held for
     `CONNECTION_MONITOR_TIMEOUT` and then closed without a handshake. The dialer keeps the same table for
     outgoing connections, so it also backs off from a peer that keeps failing.
   - A knob `TLS_THROTTLE_IGNORE_TIMEOUTS_AND_DISCONNECTS` (default false) exists so that timeouts and
     disconnects are not counted as failures.
3. **URLs.** https://raw.githubusercontent.com/apple/foundationdb/main/flow/Knobs.cpp and
   https://raw.githubusercontent.com/apple/foundationdb/main/flow/Net2.cpp . Licence: Apache-2.0 (READ,
   repository `LICENSE`).
4. **How it could apply.** (a) A dialer-side backoff table is something SNC's reconnecting peers do not
   obviously have; it would cut self-inflicted handshake load after a peer restarts with bad credentials.
   (b) The server-side throttle is a warning as much as a model: it is keyed on source IP, so anyone who
   can make handshakes fail from a peer's address (same host, NAT) gets that peer throttled. That is the
   same shape as SNC's limit L1 ("a flood from a peer's own source address lands in the protected pool").
   The existence of the ignore-timeouts knob suggests FDB met false throttling; that is my inference, I
   found no FDB text saying why the knob was added. (c) "Many handshakes per worker thread, non-blocking"
   is what SNC's single handshake thread already is; FDB's default is still the blocking pool of 64.
5. **Label.** CONFIRMED that the mechanisms exist as described. HYPOTHESIS for each application to SNC.
   UNRESOLVED: why the ignore knob was added.
6. **Read level.** READ (source). I did not find a design document for it.

## Lead 4. OpenSSH 9.8+ `PerSourcePenalties`: penalise by observed behaviour, with an exempt list

1. **SNC problem.** AFR-R-42 residual H1 and the S3 limit: "enough addresses fill the pool again";
   operator at an unknown address locked out during a flood.
2. **What the source says.** Beyond `MaxStartups` (random early drop: default `10:30:100`, refuse with
   30% probability from 10 unauthenticated connections, rising linearly to 100%) and
   `PerSourceMaxStartups`, sshd now keeps penalties per source: a source that disconnects without
   attempting authentication (`noauth`, default 1 s), exceeds the grace time (`grace-exceeded`, 10 s),
   fails authentication (`authfail`, 5 s) or crashes the daemon (`crash`, 90 s) is "refused connection
   for a period". Penalties accumulate up to `max` (10 min) and are not enforced until `min` (15 s) has
   accrued. `PerSourceNetBlockSize` groups addresses by prefix, so a /24 or /64 counts as one source.
   The table is bounded (`max-sources4/6`, 65536) with two overflow modes: `permissive` (drop old
   penalties early) or `deny-all` (refuse everyone not on `PerSourcePenaltyExemptList`). The man page
   itself warns that `noauth` "may penalise legitimate scanning tools".
3. **URL.** https://manpages.debian.org/testing/openssh-server/sshd_config.5.en.html . OpenSSH licence:
   BSD-style (UNVERIFIED RECALL). No code read.
4. **How it could apply.** SNC's stranger pool treats every new connection from an address alike, however
   many handshakes that address has just abandoned. A small bounded penalty table (address or prefix,
   strangers' pool only) would make a flooding source pay for each silent or timed-out handshake with a
   refusal period, so 64 sources times 4 slots no longer refills every second. Configured peers are the
   natural exempt list (they already have their own pool). Prefix grouping answers "an attacker with many
   addresses in one subnet". It does not answer a flood from a peer's own address, and SNC's records
   already say a firewall is the defence beyond the pool; this narrows the gap, it does not close it.
5. **Label.** CONFIRMED that sshd uses this against pre-authentication floods. HYPOTHESIS for SNC; the
   penalty durations would need SNC's own measurement (p45, C5 probes).
6. **Read level.** READ.

## Lead 5. A cheap keyed proof before the expensive handshake (OpenVPN tls-auth and tls-crypt-v2, WireGuard)

1. **SNC problem.** H1 and S2 limits L1 to L3: the protected pool is keyed on the configured source
   address "because the role is only known after the handshake the flood blocks". So a flood from a
   peer's own address shares its pool, a peer behind a different source address falls among strangers,
   and an operator at an unknown address is locked out.
2. **What the sources say.**
   - OpenVPN `tls-auth`: "adds an HMAC signature to all SSL/TLS handshake packets"; a packet without the
     right HMAC "can be dropped without further processing"; listed protections include DoS or port
     flooding, and "SSL/TLS handshake initiations from unauthorized machines".
   - OpenVPN `tls-crypt-v2` design note: the weakness of one group key ("If any client or server is
     compromised, the attacker will have access to this shared key") is fixed by giving each client its
     own key Kc, wrapped under a server key into WKc that the client sends with its first packet; the
     server unwraps it statelessly, and failures are "dropped and no error response is sent ... (DoS
     protection)". Wrapped metadata can carry a timestamp (`--tls-crypt-v2-max-age`) or a certificate
     serial for revocation checks. The note claims this "greatly improves the DoS resilience" because the
     TLS and X.509 parsers are never reached by unauthenticated peers. It does not discuss replay of the
     first packet.
   - WireGuard: every handshake message carries a MAC keyed with the responder's public key (`mac1`);
     under load the responder answers with a cookie that is a MAC of the sender's IP under a secret
     rotated every two minutes, and then requires `mac2` computed with that cookie. Stated reason:
     "computing the DH() function is CPU intensive", so the cheap check comes first, and the server "does
     not even respond at all to an unauthorized client".
3. **URLs.** https://openvpn.net/community-docs/hardening-openvpn-security.html ;
   https://github.com/OpenVPN/openvpn/blob/master/doc/tls-crypt-v2.txt (OpenVPN licence: GPLv2,
   UNVERIFIED RECALL; the page did not show it; no code read) ; https://wireguard.com/protocol
4. **How it could apply.** The idea is a pool-admission hint, not authentication: a dialer that holds
   valid cluster credentials proves it cheaply in its first bytes, and the acceptor uses that proof,
   instead of the source address, to choose the protected pool. Authentication stays the mTLS handshake.
   This is different from design alternative A (shared cluster key as the authentication), which SNC
   rejected for good reasons; a leaked hint key would only return an attacker to today's behaviour. Two
   ways it could be carried, both mine: (i) a short MAC over a timestamp in a ClientHello extension or
   prefix, checked in the existing client-hello callback (`SSL_CTX_set_client_hello_cb` is already set,
   `src/net/tls.cpp:516`); per-member keys in the tls-crypt-v2 style avoid the group-key problem.
   (ii) If resumption were adopted, a ClientHello that offers a ticket this process issued is itself such
   a proof. Costs: a wire change on every port, a new secret to provision or derive, replay inside the
   timestamp window, and it only helps peers that have the key.
5. **Label.** CONFIRMED that both systems use a pre-handshake keyed check for DoS resistance (their own
   documents say so). HYPOTHESIS that it fits SNC over TCP and TLS; both systems are UDP protocols that
   own their first packet, and I found no TLS-over-TCP system doing this. UNRESOLVED: whether OpenSSL's
   early callback can see enough to check (ii) before the expensive work.
6. **Read level.** READ (all three pages).

## Lead 6. Kafka's three connection-overload KIPs: fairness, creation rate, bounded request memory

1. **SNC problem.** AFR-R-41 (clients that never read), the "a shard accepts at most 16 connections a
   poll" mitigation of M4, and protecting the replication link during a client flood.
2. **What the sources say.**
   - KIP-402: the socket server favoured new connections over existing ones; in a connection storm this
     "can cause delays in closing existing connections, resulting in excessive memory usage" (about 48k
     of buffers per SSL connection). Fix: a fixed-size queue of 20 new connections per processor, the
     acceptor blocks when all queues are full, each processor handles a bounded number of new
     connections per iteration before existing ones, a broker-wide and per-listener `max.connections`,
     and when the inter-broker listener needs a slot the broker closes the least-recently-used client
     connection on another listener. A configurable queue size was rejected.
   - KIP-612: "Creating a new connection adds CPU overhead to the broker." Rate limits on connection
     creation broker-wide, per listener and per IP. Over the limit, accepting is delayed rather than
     refused; per IP, the connection is held up to 1 s, rechecked, then dropped, because a client that is
     dropped at once reconnects at once. Inter-broker listener connections are "permitted even if the
     configured broker-wide limit is reached". The KIP does not mention TLS.
   - KIP-72: bounds memory held by incoming requests with a pool (`queued.max.request.bytes`); when the
     pool is empty the selector mutes channels (stops reading) instead of spinning on read-ready sockets,
     and unmutes when memory returns. Caveats recorded: the bound is loose by one maximum request;
     sockets late in iteration order can starve unless keys are shuffled; "SSL transports cannot be muted
     mid-handshake".
3. **URLs.** https://cwiki.apache.org/confluence/spaces/KAFKA/pages/97553944/KIP-402+Improve+fairness+in+SocketServer+processors ;
   https://cwiki.apache.org/confluence/spaces/KAFKA/pages/152115302/KIP-612+Ability+to+Limit+Connection+Creation+Rate+on+Brokers ;
   https://cwiki.apache.org/confluence/display/KAFKA/KIP-72:+Allow+putting+a+bound+on+memory+consumed+by+Incoming+requests
   Kafka licence: Apache-2.0 (UNVERIFIED RECALL). Design pages only; no code read.
4. **How it could apply.** KIP-72's mute is the same remedy AFR-R-41's proposed fix names ("stop watching
   EPOLLIN while over it"); its starvation caveat is worth carrying into SNC's fix review (does a shard
   that is over a global bound serve connections in a fixed order?). KIP-612's "delay, then drop" is a
   cheap answer to reconnect storms that SNC's immediate close does not give. KIP-402's "evict a client
   to admit a broker" is a stronger form of SNC's reserved pool: it applies to established connections,
   not only pending handshakes.
5. **Label.** CONFIRMED for the classes of problem (each KIP states them). HYPOTHESIS for SNC, whose
   model is thread-per-shard, not Kafka's acceptor and processor threads.
6. **Read level.** READ (all three KIP pages).

## Lead 7. Redis: per-client output limits with a time dimension, and a global client-memory cap

1. **SNC problem.** AFR-R-41: "per connection it is bounded, total grows with connections" (40
   connections about 1 GB); "no client connection cap".
2. **What the sources say.** Redis has two per-client output limits: a hard limit (close as soon as it is
   reached) and a soft limit that must be exceeded "continuously" for a set time (for example 32 MB for
   10 s). Defaults differ by class: normal clients 0 (no limit), pub/sub 32 MB hard and 8 MB per 60 s
   soft, replicas 256 MB hard and 64 MB per 60 s soft. Since Redis 7.0 there is also `maxmemory-clients`:
   a cap on the aggregate memory of all client connections (query buffer, output buffer and other
   buffers); when over it, Redis disconnects clients starting with those using the most memory, as few as
   needed. "Replica and master connections aren't affected", and a connection can opt out with
   `CLIENT NO-EVICT on`, "useful for control path connections". The implementing pull request says usage
   is updated "after reading from the socket, after processing commands and after writing to the socket",
   clients are kept in size buckets (each twice the last, from under 64k to over 4G), and the check runs
   before each command and before sleeping; it calls the mechanism complementary to the per-client limit
   because that one sees only one client's output.
3. **URLs.** https://redis.io/docs/latest/develop/reference/clients/ ;
   https://github.com/redis/redis/pull/8687 . Redis licence: not shown on the pages I read (it has changed
   over time; treat as not established here). I read the documentation and the pull request description,
   not the code.
4. **How it could apply.** SNC's planned fix bounds each connection and caps the number of connections;
   the product of the two is still the worst case. An aggregate cap with largest-first eviction bounds the
   total directly and never touches the replication link or admin connections (the NO-EVICT idea maps to
   SNC's member and operator roles). The soft limit (over a threshold for N seconds) separates a client
   that is momentarily behind from one that never reads, which a single hard bound cannot.
5. **Label.** CONFIRMED (Redis documents these for exactly the slow-reader case). HYPOTHESIS for SNC's
   numbers and for per-shard accounting; SNC's per-shard threads would each need their share of the cap
   or a shared counter.
6. **Read level.** READ. The docs page does not say when the per-client limits are checked.

## Lead 8. Dialers must check the server's role: Consul states the consequence in its reference docs

1. **SNC problem.** Review finding (4): after mTLS, a dialer must check the server's role and cluster,
   not just the CA. S3 as built: `net::dial` "checks that the server is a member of the cluster, any
   name".
2. **What the sources say.**
   - Consul `verify_server_hostname`: when true, the agent verifies that servers present a certificate
     matching `server.<datacenter>.<domain>`. Default false: Consul checks "only that it is signed by a
     trusted CA". The reference says it "must be set to true to prevent a compromised client from gaining
     full read and write access to all cluster data", "including all ACL tokens and service mesh CA root
     keys".
   - FoundationDB `tls_verify_peers` can match a URI in `subjectAltName` (prefixes DNS, URI, IP, EMAIL)
     with exact, prefix (`>=`) and suffix (`<=`) operators, and several rule sets joined with `|`. The
     page has no role-specific guidance.
   - CockroachDB: a node certificate needs `CN=node` for when the node acts as a client and its addresses
     in SANs for when it acts as a server; "the same certificate is presented irrespective of whether the
     node is acting as a server or a client"; with a public CA these can be split into `node.crt` (server)
     and `client.node.crt` (client). The page does not spell out what a node checks about an incoming
     node.
   - etcd issue 8268: after 3.2 added an address check on peer certificates, clusters whose members' IPs
     were not known in advance broke; the check relied on reverse DNS, which one user called "a bit
     fragile"; some users' only workaround was disabling peer certificate auth.
3. **URLs.** https://developer.hashicorp.com/consul/docs/reference/agent/configuration-file/tls ;
   https://apple.github.io/foundationdb/tls.html ;
   https://docs.cockroachlabs.com/docs/stable/authentication.md ;
   https://github.com/coreos/etcd/issues/8268
4. **How it could apply.** Consul's default (CA only) and its documented consequence are the same defect
   class SNC's review found, in a shipped system, with the fix being a role name in the certificate that
   the dialer requires. That supports SNC's choice (role in the URI name, dialer checks it) and suggests
   one more check to ask of the client path: the C++ client accepts "a member of the cluster, any name";
   Consul's rule is the equivalent of that and is considered sufficient there, because only servers hold
   the server name. The etcd issue supports SNC's decision not to bind identity to addresses
   (`PORT_AUTHENTICATION_DESIGN.md` 5.2).
5. **Label.** CONFIRMED (Consul's reference states the attack that the role check prevents). The reading
   of the etcd issue as support for name-not-address is HYPOTHESIS.
6. **Read level.** READ for Consul, FDB and the etcd issue. PARTIAL for CockroachDB (the page lacks the
   server-side check detail; tenant-scoped URI names were not on it).

## Lead 9. Would another TLS library fix the handshake cost? Evidence says mostly no at SNC's core counts

1. **SNC problem.** Copy-ahead in TLS mode, 43 to 62 s against 60 s depending on CPU class, before kept
   connections; callgrind: ECDSA verify about 35% of dialer handshake CPU, then the X25519MLKEM768 key
   share. Also PA-2 (OpenSSL for C++, rustls for the Rust lane).
2. **What the sources say.**
   - HAProxy, "The State of SSL Stacks" (2025-05-06): OpenSSL 3.x's loss against 1.1.1 is a
     multi-thread scaling problem ("this is not a cryptography optimization issue; it's a scalability
     issue"). In the full-handshake test (RSA, 64 cores) 1.1.1 reached about 48,000 connections/s, recent
     3.x about 42,500, 3.0.x about 21,000, and "the performance is roughly the same across all libraries"
     apart from 3.0. Libraries "remained grouped until around 12-16 threads". The large gaps are in
     resumption at high thread counts (3.0 collapsing; 3.1 to 3.4 at about 22.5% of 1.1.1 with light
     locks). Their recommendation is AWS-LC for those who can rebuild often. The article gives no figures
     for 1 to 4 threads and does not benchmark BoringSSL. I read the first 100,000 of 105,363 characters.
   - Prossimo (rustls), 2025-05-13: full TLS 1.3 server handshake latency "roughly 2x lower than
     OpenSSL in our benchmarks", and rustls servers "scale almost linearly with the number of cores". It
     also records a rustls bug of the same kind: versions to 0.23.16 kept the ticket key in a mutex, with
     "substantial contention"; 0.23.17 uses a read-write lock, and default tickets per handshake dropped
     from 4 to 2. Prossimo, 2026-04-09 (rustls 0.23.37 against OpenSSL 3.6.1 and a March 2026 BoringSSL):
     rustls first in 14 of 16 tests, OpenSSL third in 12; "neither BoringSSL nor OpenSSL significantly
     improved or regressed". The numbers are only in charts, which I could not read; hardware is not
     stated in the text; ML-KEM handshakes are not mentioned.
   - OpenSSL 3.5 release notes: "The default TLS keyshares have been changed to offer X25519MLKEM768 and
     and X25519" (sic), and the default group list prefers hybrid post-quantum groups.
3. **URLs.** https://cdn.haproxy.com/blog/state-of-ssl-stacks ;
   https://www.memorysafety.org/blog/rustls-server-perf/ ;
   https://www.memorysafety.org/blog/26q1-rustls-performance/ ;
   https://openssl-library.org/news/openssl-3.5-notes
4. **How it could apply.** (a) On a 4-vCPU box SNC is far below the thread counts where OpenSSL 3's
   contention shows, so swapping the C++ library would not by itself have fixed copy-ahead; removing
   handshakes (kept connections, done) was the right lever. This is my inference from HAProxy's "grouped
   until 12-16 threads"; they did not measure 4 threads or ECDSA, and none of these benchmarks use mutual
   authentication or the ML-KEM hybrid. (b) For the Rust lane, rustls's published results support PA-2,
   and its ticket-key mutex bug is a reminder to check for a process-wide lock in any resumption path.
   (c) A small, measurable item: SNC's `tls.cpp` sets no group list (I found no group call in it), so by
   the 3.5 default a dialer generates two key shares (the hybrid and plain X25519) per handshake.
   Restricting the list so only the hybrid share is sent would save the extra X25519 key generation on
   every remaining one-shot dial without changing which group is negotiated. I have not measured it, the
   saving is probably small next to ML-KEM and the ECDSA verifies, and the resumption proposal records
   that changing groups "is a security decision", so this is for cody.
5. **Label.** (a) HYPOTHESIS. (b) CONFIRMED for the rustls bug and claims as published; HYPOTHESIS that
   they hold for SNC's mutual-TLS workload. (c) CONFIRMED that 3.5 offers both shares by default;
   HYPOTHESIS that trimming it helps measurably.
6. **Read level.** READ for HAProxy (first 95%) and the OpenSSL notes; READ for the text of both Prossimo
   posts, with their charts unread (so no rustls numbers are given here).

## Lead 10. Rust lane: TLS on a completion-based (io_uring) runtime

1. **SNC problem.** Item (5): thread-per-core, io_uring, non-blocking TLS for the planned Rust networking
   (`snc_rs_server` today "refuses any non-loopback `--host`").
2. **What the sources say.**
   - rustls has an "unbuffered" API (`rustls::unbuffered`): it "does not internally buffer TLS nor
     plaintext data", performs no IO, does not use `Read`/`Write`, and is a state machine the caller
     drives (states include EncodeTlsData, TransmitTlsData, ReadTraffic, WriteTraffic). It is "usable in
     no-std context". The page does not itself mention io_uring; its examples are std, non-async.
   - Linux kTLS (kernel 7.3 doc): after a user-space handshake, `setsockopt(TCP_ULP, "tls")` then
     `TLS_TX`/`TLS_RX` with the keys; "only the symmetric encryption is handled in the kernel". Control
     records (alerts, handshake messages) arrive with a record-type cmsg and "if no cmsg buffer is
     provided, an error is returned". On a TLS 1.3 KeyUpdate, receive is paused until user space installs
     the new key; a read in between fails with `EKEYEXPIRED`; "the kernel will not check for key/nonce
     reuse". `TLS_RX_EXPECT_NO_PAD` (TLS 1.3) allows decryption straight into user buffers and is for
     trusted peers. The page does not mention io_uring or splice.
   - The `ktls` crate: "Configures kTLS ... for any type that implements `AsRawFd`, given a rustls
     `ServerConnection`"; MIT or Apache-2.0. The page I reached was only the README header.
   - `monoio-rustls` 0.4.0: "Asynchronous TLS streams wrapper for Monoio based on Rustls" (acceptor,
     connector, split read and write halves). The page I reached says nothing about buffer ownership.
3. **URLs.** https://docs.rs/rustls/latest/rustls/unbuffered/index.html ;
   https://docs.kernel.org/7.3/networking/tls.html ;
   https://docs.rs/crate/ktls/6.0.2/source/README.md ; https://docs.rs/monoio-rustls
4. **How it could apply.** Two workable shapes for the Rust lane, both my reading: (i) rustls unbuffered
   plus the engine's own io_uring reads and writes, where the engine owns every buffer (which fits SNC's
   explicit output bounds, R-41); (ii) rustls handshake, then kTLS, after which the socket behaves like a
   plain one for io_uring. For (ii) the kernel doc's caveats are the work items: post-handshake messages
   (TLS 1.3 tickets if ever enabled, KeyUpdate, alerts) need cmsg handling, and `TLS_RX_EXPECT_NO_PAD` is
   reasonable only on member-to-member links. SNC's design already has kTLS as "a later lever" for C++;
   R640 run 2 measured TLS at 0.987x plain throughput, so there is no measured need for it now.
5. **Label.** HYPOTHESIS throughout: none of these sources states that the combination works on io_uring.
   UNRESOLVED: whether io_uring recv returns the kTLS record-type cmsg in all needed modes; I found no
   authoritative page.
6. **Read level.** READ for rustls unbuffered and the kernel doc; PARTIAL for `ktls` and `monoio-rustls`.

## Lead 11. Half-close in TLS mode (AFR-R-43) and what SNC's EOF option implies

1. **SNC problem.** AFR-R-43: "A half-closed client loses the answers to its writes"; fix direction "on
   end of input keep the connection until held answers are flushed". In TLS mode the question is what
   counts as end of input.
2. **What the sources say.** OpenSSL `SSL_shutdown(3)` (3.5.3 as packaged by Ubuntu): "Calling
   SSL_shutdown() only closes the write direction of the connection; the read direction is closed by the
   peer"; after the peer's close_notify, `SSL_read` reports end of file and the application "may choose
   to write additional application data using SSL_write(3) before" its own shutdown. For peers that close
   the transport without close_notify, `SSL_OP_IGNORE_UNEXPECTED_EOF` can be set, but then the end of
   file "does not receive cryptographic protection" and the application may be open to truncation; it
   should be used only where the application protocol itself marks the end of data.
   UNVERIFIED RECALL: TLS 1.3 (RFC 8446 section 6.1, kept in RFC 9846) changed close_notify to close only
   the sender's write side, where earlier versions required the receiver to answer and discard pending
   writes. I could not reach that section of the RFC in this run.
3. **URL.** https://manpages.ubuntu.com/manpages/questing/man3/SSL_shutdown.3ssl.html
4. **How it could apply.** FACT from SNC source: `src/net/tls.cpp:493` sets
   `SSL_OP_IGNORE_UNEXPECTED_EOF`. So in TLS mode a bare TCP FIN and a close_notify both read as clean
   end of input. For the R-43 fix in TLS mode, the OpenSSL page confirms the server may go on writing
   held answers after the client's close_notify, which is what the fix needs. Worth a reviewer's look:
   whether treating a bare FIN as a clean half-close is acceptable on each channel, given that SNC's
   frames are length-prefixed (so a cut inside a frame is detectable, but a cut between frames is not).
5. **Label.** CONFIRMED that OpenSSL permits writes after the peer's close_notify. HYPOTHESIS on the
   per-channel truncation question; I did not trace how SNC uses the option beyond that line.
6. **Read level.** READ (man page). RFC part UNVERIFIED RECALL.

## Lead 12 (minor). Deadlines that grow with progress: Apache `mod_reqtimeout`

1. **SNC problem.** The pending pool's fixed 1 s per handshake, and Duet's byte-dribbling cases.
2. **What the source says.** `RequestReadTimeout handshake=timeout[-maxtimeout][,MinRate=rate] ...`: a
   stage (TLS handshake, headers, body) gets an initial timeout that is extended "whenever data is
   received" according to a minimum byte rate, up to a maximum. Default
   `handshake=0 header=20-40,MinRate=500 body=20,MinRate=500` (the handshake stage is off by default).
3. **URL.** https://httpd.apache.org/docs/trunk/mod/mod_reqtimeout.html
4. **How it could apply.** SNC's flat 1 s is stricter than Apache's default and already bounds dribbling;
   the min-rate form would only matter if 1 s proves too short for a slow, loaded legitimate peer (the
   delayed-Hello case, `r42_delayed_hello.py`): a short initial deadline that genuine progress extends to
   a hard cap lets the first-byte deadline be tighter than the whole-handshake deadline.
5. **Label.** CONFIRMED as a slow-client defence in Apache. HYPOTHESIS for SNC, and low value.
6. **Read level.** READ.

---

## Cross-cutting observations (mine, not from a source)

- H1 has no clean prior-art answer that I found for TCP plus TLS: every system I read either reserves
  capacity by address or listener (SNC, Kafka, PostgreSQL), penalises by address (sshd, FoundationDB), or
  moves a keyed check ahead of the handshake (OpenVPN, WireGuard, both UDP). Lead 5 is the only one that
  removes the dependence on source address; it costs a wire change.
- I found no public source for TLS client puzzles in deployed use, and did not pursue stateless
  HelloRetryRequest cookies: over TCP the source address is already validated by the TCP handshake, so
  they would not help H1 (my reasoning, not a source).

## Could not reach / only partly read

- `https://researcher.ibm.com/blog/openssl-quantum-safe-cnsa` (OpenSSL 3.5 group and key-share syntax):
  redirected to a 404. The key-share default is taken from the OpenSSL 3.5 release notes instead.
- `https://docs.openssl.org/3.0/man3/SSL_CTX_set_session_ticket_cb`: only the navigation rendered. Used
  the Debian-packaged copy of the same man page.
- `https://sources.debian.org/src/openssl/3.5.5-1/include/internal/ktls.h`: bot-check page; left
  untouched; OpenSSL's kTLS build and kernel requirements not read.
- `https://www.rfc-editor.org/rfc/rfc9846.html`: only the first 120,000 characters were available
  (through section 4.3.10); sections 4.7.1 (tickets) and 6.1 (closure) not read. Direct download of the
  text version was refused by this session's network settings.
- `https://cdn.haproxy.com/blog/state-of-ssl-stacks`: the last 5,363 of 105,363 characters not read.
- Prossimo rustls posts: text read; all numeric results are in charts I could not read.
- `https://www.github.com/redpanda-data/seastar/pull/106` (Seastar OpenSSL backend): a closed draft about
  a shutdown bug; nothing usable on handshake design, resumption or io_uring. No Seastar TLS lead is
  reported. ScyllaDB/Seastar io_uring plus TLS discussions: not found.
- `https://github.com/apple/foundationdb/pull/12474`: a do-not-merge handshake-timeout change; noted only
  that its discussion says the change "can introduce new handshake errors in a large scale testing". Not
  used as a lead. `flow/TLSConfig.actor.cpp` returned 404 on `main`.
- CockroachDB authentication page: no detail on what a node checks about a connecting node, nothing on
  tenant-scoped names or `cert-principal-map`.
- `ktls` crate and `monoio-rustls`: only summary pages reached. tokio-uring and glommio TLS: search
  results only, nothing read, not reported.
- Kafka's own network-layer page and the muting mechanism in code: not read (KIP-72 describes muting).
- HAProxy and nginx handshake-rate controls: search results only, not read, not reported.
- Licences marked UNVERIFIED RECALL above (OpenSSL, OpenSSH, OpenVPN, Kafka) were not confirmed at
  source. Redis's licence is not established here. FoundationDB (Apache-2.0) and the `ktls` crate (MIT or
  Apache-2.0) were read.
