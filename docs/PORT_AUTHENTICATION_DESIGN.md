# Port authentication design (AFR-D-07)

Status: **PROPOSED. Authorizes nothing.** Docs only: no engine, tool, test or dependency change. Implementation,
the new dependency (section 8) and each slice (section 12) need cody's explicit yes after Codex and Duet review.

Answers decision **AFR-D-07** (trust model, `docs/SNC_GUARANTEES.md` section 12) for the C++ reference and the
Rust lane, and is the mechanism behind guarantees AFR-G-40, G-41, G-63 and G-64. Ruling AFR-R-21 depends on it.

Evidence labels (`docs/ENGINEERING_PRINCIPLES.md`): **FACT** checked in this repository (source line, doc or run),
**EXT** a guarantee or statement of another system, from its primary source (section 14), **INF** an inference for
SNC, **HYP** unverified, to be measured or tested.

## 1. Recommendation in one paragraph

Put **mutual TLS 1.3** under every SNC TCP listener (client data, replication, seed, node link, admin, witness),
with **one private CA per cluster**. Each certificate carries exactly one URI name,
`snc://<cluster>/<role>/<name>`, with role `member`, `operator` or `client`. A peer that does not present a valid
certificate from the cluster's CA, for the right cluster and a role the port accepts, gets no byte of SNC protocol:
the connection ends in the handshake. Inside the TLS stream every SNC frame stays byte for byte as it is today. TLS is
**mandatory on any listener bound to a non-loopback address** and optional on loopback (CI, the R640 benchmarks).
No plaintext fallback, no negotiation, no in-band upgrade. Session identity (`client_id`) is not bound to the
principal in this design; that stays with AFR-D-05.

## 2. Problem and what is recorded today

FACT: no SNC port authenticates its peer (`README.md:43`; `docs/LISTENER_EXPOSURE.md` section 6;
`docs/CORE_CONTRACTS.md` Security). Listeners bind loopback by default since #141 (`--host`), which reduced exposure
but "is not authentication" (`docs/LISTENER_EXPOSURE.md` 6). Known limits that trace back to it:

| Record | What a peer that reaches the port can do today | Source |
|---|---|---|
| AFR-R-21 / AFR-F-02 item 4 | forge a Paxos `COMMIT` or a `PREPARE` base value; the witness persists it as chosen and others may adopt it | `docs/AFR_001_INVENTORY.md` AFR-F-02; `tools/paxos.h:142-167` |
| AFR-R-21 / item 5 | send a Hello that passes the checks (its values are published by `HEALTH`), take over a standby's link and inject WAL records | `src/core/replication.cpp` `Receiver`; `docs/REPLICATION.md` "Stray connections" |
| AFR-R-29 (forgery part) | after such a Hello, send a lease frame that extends a standby's read lease (stale reads) | `docs/SNC_GUARANTEES.md` R-29 |
| AFR-R-21 / item 3 | `PROMOTE` a standby (no term or identity guard) | AFR-F-02 item 3 |
| AFR-R-21 / item 6, G-63 | read a full checkpoint from the seed port (all-zero uuid), object payloads by `MOVE HAVE` / `MOVE EXPORT` | AFR-F-02 item 6 |
| AFR-G-05 | win authority with values `HEALTH` publishes (space uuid, term) | `docs/SNC_GUARANTEES.md` G-05 |
| AFR-R-42 residual | a Hello-less flood is bounded (4 pending, 1 s, #297), but a forged Hello still takes over, and a flood can still delay a slow reconnect | `docs/REPLICATION.md:113-124` |
| AFR-R-41 open item | no connection limit or idle deadline on the client port; a newest-refused cap alone lets idle sockets lock clients out | `docs/AFR_R41_R45_DUET_FINDINGS.md` R-41 |
| Space lineage N4 | the slot-move lineage check trusts a value relayed over the admin port; it stops misconfiguration, not an attacker | `docs/AFR_SPACE_LINEAGE.md` section 7 |
| AFR-G-23 / G-65 open | a client that knows another's `client_id` acts as its session | `docs/SNC_GUARANTEES.md` G-65 evidence |

The guarantee text a mechanism must meet already exists (FACT, `docs/SNC_GUARANTEES.md` section 10): G-40
authentication, G-41 authorization, G-63 data leaves only to authenticated parties, G-64 cluster identity, G-44 audit
trail, with resource exhaustion (G-45) kept separate. AFR-D-07's standing recommendation is "mutual TLS for transport
identity, plus a cluster id in every consensus and replication message; capabilities for management principals".
This design takes the first part, replaces the second with a name check (section 5.3), and defers the third
(section 11).

## 3. Threat model

In contract (INF, from SNC_GUARANTEES 1.2 "a peer that is not part of the cluster ... covered for authentication
and authorization; a compromised authenticated member is out of contract"):

- **T1. Any host that can open a TCP connection to a port**: another LAN device, a scanner, a misdirected
  `--peers` entry from another cluster, a process on another VM. cody's lab sits behind a UniFi firewall with IPS,
  a reverse proxy and CrowdSec (memory note, 2026-11-16); those reduce T1's population but are not SNC guarantees.
- **T2. An on-path attacker on the LAN** (ARP or DHCP spoofing, a compromised switch port) who can read, inject,
  drop and reorder packets of an established connection. INF: on a flat LAN this is cheap, so a design that
  authenticates only the connection's first message and leaves the rest of the stream unprotected does not close
  item 5 (WAL injection after a genuine Hello).
- **T3. A misconfigured but honest member**: a node of cluster A pointed at cluster B, a test node pointed at the
  lab. Mistakes, not attacks (AFR-G-64's "identity binding only stops mistakes").

Out of contract (stated, not solved): a compromised member or a stolen member key; root on a node; the CA private
key; Byzantine behaviour of an authenticated peer; traffic analysis; denial of service by volume (G-45 covers memory
and CPU bounds separately). Section 10 lists what follows from these exclusions.

## 4. Prior art (adopt ideas, not systems)

| System | What it does | Idea taken | Not taken, why |
|---|---|---|---|
| etcd (EXT) | separate client and peer TLS, `--peer-client-cert-auth` checks peers' client certificates against the CA; `--peer-cert-allowed-cn` admits only an exact Common Name; with client auth on, the certificate's CN is the user name; auto-TLS self-signed certificates "don't authenticate identity" | one CA rule plus a name check; the identity of a client comes from its certificate, not a password | auto-TLS (no authentication); CN matching (deprecated in favour of SAN, see MongoDB) |
| FoundationDB (EXT) | "TLS-enabled servers will only communicate with other TLS-enabled servers and TLS-enabled clients"; peer rules `tls_verify_peers` (default `Check.Valid=1`); since 6.1 TLS and plaintext on two ports at once for a no-downtime conversion; certificates refreshed from disk on a cadence | whole cluster in one mode; verification as a small rule set | dual ports and live reload: SNC has no production deployment to convert, so a flag-day restart is enough (INF); reload is a later convenience |
| MongoDB (EXT) | internal auth by **keyfile** (shared password, SCRAM challenge-response, at least one common key on every member, file must not be group or world readable) or by **x.509** (mTLS, one CA issues all member certificates, members share O/OU/DC, SAN must match) | key files refused when readable by others; members identified by a shared attribute (our `member` role) issued by one CA | keyfile auth: it authenticates the handshake only, the page presents TLS as the channel protection (T2 stays open), and RFC 9257 lists the group-PSK risks below |
| CockroachDB (EXT) | TLS 1.3 certificates required for node-to-node authentication; client certificate `CN=<user>` maps to the SQL user; revocation by rotating certificates | node and client principals from one CA, short provisioning tool | CN instead of SAN |
| Redis (EXT) | `tls-port` beside `port`, `port 0` to disable plaintext; `tls-auth-clients` default mutual TLS; `tls-replication`, `tls-cluster` for internal links; the docs state TLS lowers achievable throughput | mTLS by default on every link class; the throughput cost must be measured | plaintext and TLS side by side (a downgrade surface we do not need) |
| PostgreSQL (EXT) | SCRAM without channel binding lets a relaying fake server authenticate; `SCRAM-SHA-256-PLUS` binds to the TLS certificate | INF: any password or token scheme must be bound to the TLS channel, which is why this design uses the certificate itself and adds no password step | SCRAM and a password store: an extra state machine and credential store with no gain over certificates for service clients |
| SPIFFE X.509-SVID (EXT) | identity as exactly one URI SAN, `spiffe://<trust domain>/<path>`; validators reject more than one URI SAN; a trust domain maps to a CA bundle | identity shape: one URI SAN, cluster = trust domain, one CA per trust domain | the SPIFFE scheme name, workload API and bundle format: no need, no dependency |
| RFC 9257 (EXT) | with one external PSK shared by a group, "any group member can impersonate any other group member"; removing a member means a new PSK for all; PSKs need at least 128 bits of entropy | reason to reject a shared cluster key | |
| Linux kTLS (EXT) | the kernel can take over the TLS record layer (software `TLS_SW` or NIC `TLS_HW`) once user space installs the connection's keys | a later lever if the measured cost fails (section 9) | not in the first slices |

## 5. Design

### 5.1 One transport for every listener

FACT: SNC listens on six kinds of TCP port, all plain TCP (`docs/LISTENER_EXPOSURE.md` section 1): client data (one
per shard, `src/net/conn_set.cpp`), admin (`tools/ha.h`, `tools/admin_loop.h`), witness (`tools/snc_witness.cpp`),
seed (`src/core/seed.cpp`), node links (`src/core/node_link.cpp`), standby replication (`src/core/replication.cpp`).
Outgoing connects are made in the same files plus `src/net/client.cpp`, `src/net/cluster_client.cpp` and
`tools/migrate.h`.

Proposed: each of these wraps its socket in a TLS 1.3 session after `accept` or `connect` and before the first SNC
byte. Rules:

1. **TLS 1.3 only**, no TLS 1.2 or earlier, no 0-RTT early data (EXT: RFC 8446 section 8, early data is replayable;
   INF: a replayed request must never reach a shard). No session tickets in the first slices (one fewer state to
   reason about; HYP: not needed for cost, see 9).
2. **Mutual**: both sides present a certificate and verify the other's chain to the cluster CA. A server that gets
   no client certificate ends the handshake.
3. **ALPN names the protocol**: `snc-client/1`, `snc-repl/3`, `snc-seed/1`, `snc-link/1`, `snc-admin/1`,
   `snc-witness/1`. A peer that dials the wrong port fails the handshake (`no_application_protocol`) instead of
   sending frames the other side misparses. INF: cheap, supported by OpenSSL, rustls and Python `ssl`, and it puts a
   version on every handshake, which AFR-D-06 asks for.
4. **Frames unchanged.** Inside the stream, `ReqHeader` (48 bytes), `RespHeader`, replication `Hello` (64) and
   `HelloAck` (32), Paxos and admin lines are exactly today's bytes (`include/snc/wire.h`,
   `src/core/replication.h`). The Hello's space uuid, history, term and authority checks stay: they now guard against
   T3 mistakes, as G-64 intends.
5. **One mode per process.** `--tls-dir DIR` turns TLS on for every listener and every outgoing connection of that
   process. Without it the process may bind only loopback: start is refused (exit 2) when any bind or advertised
   address is non-loopback and `--tls-dir` is absent, extending the refusals of `docs/LISTENER_EXPOSURE.md` 2.2.
   There is no per-port switch, no plaintext port beside a TLS port, and no STARTTLS-style upgrade, so there is no
   downgrade path.

### 5.2 Identity: one URI name per certificate

Each certificate has exactly one URI Subject Alternative Name:

```
snc://<cluster>/<role>/<name>
cluster  [a-z0-9-]{1,63}         set per cluster; the same value as --cluster-name
role     member | operator | client
name     [a-z0-9._-]{1,63}       node, witness, operator or application name; for logs and the future audit trail
```

A certificate with zero or more than one URI SAN, another scheme, a malformed name or an unknown role is refused
(SPIFFE's rule, EXT). `member` covers `snc_server` nodes and `snc_witness` processes; `operator` covers `snc_ctl`,
the lab drivers and test harnesses; `client` covers applications. No CN matching. The certificate's DNS or IP SANs
are **not** checked: identity is the URI name and the CA, not the address (INF: nodes move between addresses in the
lab, and address checks add nothing against T1 once the CA is private; they would against a shared public CA, which
section 7 rules out).

### 5.3 Who is accepted where

Checked after the handshake, before any SNC byte is read:

1. The chain verifies to the CA in `DIR/ca.pem` and the certificate is inside its validity period.
2. `<cluster>` equals this process's `--cluster-name`. This is the cluster identity of G-64 for T3: two clusters
   that wrongly share a CA still cannot talk. It replaces AFR-D-07's "cluster id in every message" with a check on
   the channel, which needs no wire change (INF: every message on an authenticated connection is bound to that
   connection's peer, so a per-message id adds nothing against T1 or T2).
3. `<role>` is allowed on this port:

| Port | member | operator | client |
|---|---|---|---|
| client data | no | yes | yes |
| replication, seed, node link | yes | no | no |
| witness | yes | yes | no |
| admin | yes | yes | no |

`member` on the admin port is needed because nodes ask each other `HEALTH` and `MOVE ROLE`
(FACT, `tools/snc_server.cpp:933`, `:1039`). This table is the coarse authorization of G-41 for the first slices:
per-verb authorization (for example `HEALTH` for anyone authenticated, `PROMOTE` for operators only) is a later
refinement and listed as open (section 11). No per-member name check is made on replication or Paxos: an
authenticated member that lies is a compromised member, out of contract (section 3); the name is logged.

### 5.4 Refusal and failure semantics

- **Unauthenticated or wrong-cluster peer**: the handshake fails with a TLS alert (`certificate_required`,
  `bad_certificate`, `unknown_ca`, `certificate_expired`, `no_application_protocol`) and the connection closes.
  Nothing was read from it, so no state changed and nothing was disclosed (G-40's "an unauthenticated request changes
  no state"). The server logs once per peer address per minute: address, reason, and the presented URI name if any.
- **Authenticated, wrong role**: the server sends the TLS `access_denied` alert (EXT: RFC 8446 6.2, "a valid
  certificate ... was received, but ... the sender decided not to proceed") and closes. Clients report it as an
  authorization error, distinct from a network error.
- **Handshake deadline and pending cap**: a connection that has not finished its handshake is *pending*. The
  replication receiver's existing rule (FACT, `Receiver::kMaxPending = 4`, `kHelloNs = 1 s`, oldest from the busiest
  address evicted, `src/core/replication.h:305-310`) becomes the rule for every listener's pending handshakes, with
  a per-port count. A pending connection never displaces an authenticated one. This turns R-42's "a forged Hello
  takes over" into "only a member's Hello can take over", and gives R-41's open item its missing split: an idle
  deadline can be strict for unauthenticated sockets without touching authenticated ones.
- **Own credentials bad at start** (missing, unreadable, key readable by group or others, certificate expired or
  not yet valid, key does not match certificate, URI name malformed or for another cluster): refuse to start,
  exit 2, with the file and reason. MongoDB's permission rule (EXT). Warn at start when the certificate expires
  within 30 days.
- **Clocks**: certificate validity reads the wall clock. INF: a node whose clock is badly wrong refuses or is refused
  by peers, which is a liveness failure, never a safety one; consistent with G-46 (timing affects liveness only).
  Stated as an operator requirement: run NTP.
- **Mid-stream failure** (a TLS record that fails its integrity check, T2 tampering): the connection is closed, the
  same path as a dropped TCP connection today. Every protocol already treats a lost connection as covered network
  failure, so no new recovery rule is needed (INF; to be confirmed per protocol by the slice tests, section 13).

### 5.5 Key and certificate provisioning

A small script, `tools/snc_certs.sh`, wrapping the `openssl` command line (FACT: OpenSSL 3.0.13 here; it is already
on every Ubuntu host):

```
snc_certs.sh ca     <cluster>                 # once, on the operator's machine: ca.key (0600, stays there), ca.pem
snc_certs.sh issue  <cluster> <role> <name>   # writes <name>/ca.pem, cert.pem, key.pem (0600)
```

- Keys: ECDSA P-256. INF: supported by OpenSSL, rustls (webpki) and Python `ssl` alike; Ed25519 would also do, P-256
  has the widest client support.
- Lifetimes: CA 10 years, leaf certificates 1 year by default (`--days`).
- The CA key never goes to a node. A node's `--tls-dir` holds `ca.pem`, `cert.pem`, `key.pem`.
- **Rotation**: issue a new certificate, replace the files, restart the process (rolling, one node at a time; the
  old and new certificate are from the same CA, so the cluster keeps talking). No live reload in the first slices.
- **Revocation**: none in the first slices (no CRL, no OCSP), like CockroachDB's rotation-based guidance (EXT). To
  remove a principal before its certificate expires, rotate the CA: new CA, re-issue every certificate, rolling
  restart with both CAs in `ca.pem` during the change. Section 10 records the gap.
- Test harnesses create a throwaway CA per run in their scratch directory and delete it with the rest (standing
  cleanup rule).

### 5.6 Wire-format and contract impact

- **Byte stream**: every port's bytes change (TLS records), so an old binary cannot talk to a TLS-enabled one. No SNC
  frame layout changes; G-49's byte specifications stay valid inside the stream.
- **On-disk**: none. No WAL, checkpoint, superblock or witness-state format changes.
- **Contracts**: G-40 moves from ABSENT to implementable; G-41, G-63, G-64 partly (section 10 table). No frozen
  contract (R2′, R9, D-06, Y-items) is touched. AFR-D-07 itself is an owner decision.

## 6. Migration

- Today's clusters are lab and test clusters only; nothing in production (INF from the project record). So: **flag
  day per cluster**. Stop the cluster, issue certificates, restart every process with `--tls-dir` and
  `--cluster-name`. Rolling back = restart without them, which forces loopback-only binding.
- Loopback deployments (CI, R640 benchmark cards, unit tests) are unaffected until they choose TLS. INF: the frozen
  benchmark baselines and Track B numbers stay comparable because their runs never pass `--tls-dir`.
- Clients: `src/net/client.cpp`, `cluster_client.cpp`, `snc_load`, `snc_ctl`, `lab.py` and the Python tests take the
  same `--tls-dir` (Python: stdlib `ssl`, no new package).
- Mixed versions are not supported with TLS on: an old node cannot join a TLS cluster, and the handshake failure
  says so in its log.

## 7. Alternatives considered

| Option | Why not |
|---|---|
| **A. Shared cluster key, custom HMAC challenge-response at connect** (MongoDB keyfile style) | authenticates the first message only; T2 can inject WAL records after a genuine Hello, so item 5 stays open. Closing that needs a per-frame MAC with sequence numbers and key derivation: a home-made secure channel, the thing TLS already is. Group key risks per RFC 9257 (any member impersonates any other; removing one means re-keying all). |
| **B. TLS 1.3 with one external PSK** (no certificates) | same group-PSK risks (RFC 9257); rustls's feature list (EXT) does not list external PSKs, so the Rust lane might not have it (INF, to verify if this option is reopened). Saves only the certificate step of provisioning. |
| **C. Network only** (firewall, VLAN, WireGuard between nodes) | gives no principal and no role, does nothing for local users or a host inside the VPN; fine as defence in depth (the lab already has it), not as G-40. |
| **D. Server-only TLS plus an `AUTH <token>` verb or SCRAM** (Redis, PostgreSQL) | a credential store and an extra pre-auth protocol state on every port; must be channel-bound to be safe (PostgreSQL EXT); certificates give the same principal with no extra protocol. Could be added later for human users on the client port only. |
| **E. Plain TLS per link class, separate CAs per port class** (etcd's client vs peer CAs) | two CAs to manage; the role in the URI name already separates classes with one CA. |
| **F. Cluster id inside every message** (AFR-D-07 as written) | a wire change in every protocol that adds nothing once the channel is authenticated and bound to the cluster (5.3 item 2). |

## 8. Dependencies (need cody's authorization)

- **C++ reference: OpenSSL 3 (`libssl`, `libcrypto`)**, the system library, linked like `liburing` and `libxxhash`
  are today (FACT: `CMakeLists.txt` finds system libraries; `libssl-dev` 3.0.13 installed here). Apache 2.0 licence.
- **Rust lane (later, when the Rust engine gets networking): `rustls`**, pure Rust, TLS 1.3, client authentication
  supported (EXT: rustls features page). Not added now; the Rust engine has no network auth today and Rust work is
  stopped.
- **Python harness**: stdlib `ssl`. Nothing new.

## 9. Cost (all HYP until measured)

Where it lands: the client data path (TLS record encryption per batch of frames), replication shipping, and one
handshake per connection. Admin and HA connections are one-shot by design (FACT, K0 design #130: "HEALTH + whole HA
path stay one-shot"), so every `HEALTH` probe pays a full handshake.

| Measurement | Hypothesis | Proposed limit (set before results) |
|---|---|---|
| client throughput, durable writes, loopback single node, TLS vs plain | AES-GCM with AES-NI encrypts far faster than the measured ~650k ops/s of small frames need; the cost is per-record overhead and extra copies | at most 10% throughput loss, at most 10% p99 increase (the same numbers the D-02 direction used) |
| sync replication acknowledgement latency | small: records are batched per flush | at most 10% p99 increase |
| handshake time on a LAN, one-shot `HEALTH` | about 1 ms or less per connection | failover detection (K0: 1028-1056 ms) moves by under 5% |
| CPU per handshake on a shard thread | a few hundred microseconds per handshake (ECDHE plus a signature each way) | no shard-thread stall over the G-47 budget; if exceeded, handshakes move to an acceptor thread |
| memory per TLS connection | tens of KiB per session | stated in the slice, counted against R-41's per-connection bound |

If the client-path limit fails, the first lever is kTLS (the kernel record layer, EXT), which OpenSSL 3 can enable;
the second is larger records per write. Both are measured changes of their own, not part of the first slices.

## 10. What it closes, and what it does not (disprove the design)

### 10.1 Closes (once its slice is implemented and tested)

| Limit | Result | Against |
|---|---|---|
| forged `COMMIT` / `PREPARE` (R-21 item 4) | refused: no Paxos byte without a member or operator certificate | T1, T2 |
| forged Hello, receiver takeover, WAL injection (R-21 item 5) | refused: replication accepts members only, and TLS protects every later record | T1, T2 |
| forged lease frame (R-29 forgery part) | refused, same reason | T1, T2 |
| `PROMOTE` by a stranger (item 3) | refused: admin needs member or operator | T1, T2 |
| seed checkpoint, `MOVE HAVE` / `EXPORT` disclosure (item 6, G-63) | refused to non-members; encrypted on the wire | T1, T2 |
| G-05: authority from `HEALTH`-learnable values | those values no longer suffice; the certificate is required | T1 |
| R-42 residual "forged Hello takes over" | closed; a Hello now needs a member | T1 |
| cross-cluster mistakes (G-64 for T3) | refused by the cluster name in the URI and by ALPN | T3 |
| N4 lineage check over the admin port | the relayed value now comes from an authenticated operator or member | T1 |

### 10.2 Does not stop (attacks and limits that remain)

1. **A compromised member or a stolen member key** can do everything a member can: forge `COMMIT`, inject WAL,
   `PROMOTE`. Out of contract by SNC_GUARANTEES 1.2. Byzantine tolerance is not offered.
2. **Theft of the CA key** lets the thief mint any principal. Keep it off the nodes; nothing in SNC can detect this.
3. **No revocation.** A decommissioned node, a leaked operator certificate or a fired application keeps access until
   its certificate expires or the CA is rotated (5.5). One-year default lifetime makes that window long; shorter
   lifetimes or a deny list are later options.
4. **Loopback without TLS.** Any local user or process on the host still reaches every loopback port, as today
   (`docs/LISTENER_EXPOSURE.md` 6). Passing `--tls-dir` on loopback closes it; making that the default is a choice
   for later, because it would touch every benchmark card.
5. **An authenticated client acting as another client's session**: `client_id` is still caller-chosen (G-23, G-65
   open item). Binding sessions to the principal changes the session record, an on-disk format item; it belongs to
   AFR-D-05 (server-issued SessionID), not here.
6. **Coarse authorization.** Any operator can do every admin verb; any client can call every op on every object.
   G-41's per-verb and G-44's audit trail are not delivered.
7. **Pre-authentication denial of service.** The server computes its key share and signature before it knows who the
   client is, so a handshake flood from many addresses costs CPU and pending slots. The pending cap and deadline bound
   memory, not CPU, and a flood can still delay a legitimate reconnect, as R-42 records today. G-45 and the firewall
   are the defence.
8. **Authenticated denial of service**: R-41 (unread output, connection count) and similar bounds must hold for
   authenticated peers too; this design only splits the pending pool off.
9. **Clock faults** make certificates look expired or not yet valid: peers refuse each other (liveness only, 5.4).
10. **Operator mistakes**: issuing `member` to the wrong host, or copying a key into a shared directory. The
    permission check catches only the second, and only on the node.
11. **Library defects**: OpenSSL and rustls have had CVEs; this design moves trust onto them and onto keeping them
    patched.
12. **Traffic analysis**: sizes and timing of records still show load and roughly which operations run.
13. **Replay of whole requests** by a legitimate client is not an attack TLS addresses; dedup (sessions) handles
    retries. TLS does stop an on-path party from replaying records within or across connections (0-RTT off).

## 11. Out of scope

Per-verb authorization and capability tokens (G-41 refinement); the audit trail (G-44); session-principal binding
(AFR-D-05); certificate revocation lists, OCSP, live reload, session resumption; human user passwords; encryption at
rest; multi-tenant isolation; the networking OS. The witness's validation of placement values (G-39) is a separate
item: authentication does not make a member's value well-formed.

## 12. Proposed slices (each needs cody's yes)

1. **S1 member channels**: replication, seed, node links; `--tls-dir`, `--cluster-name`, the start refusals, the
   cert script, the pending rule shared with R-42. Closes items 5, 6 (seed) and the R-29 forgery.
2. **S2 control channels**: witness and admin, role table. Closes items 3, 4, 6 (`MOVE`), and the N4 dependency.
3. **S3 client channel**: client data port, client libraries, tools and Python harness; cost measurement of
   section 9 against the limits above (loopback first, R640 only by cody's card).
4. Later, separately decided: kTLS if S3's cost fails; per-verb authorization; session binding under AFR-D-05; Rust
   transport with rustls when the Rust engine gets networking.

## 13. Verification each slice must show

- Per port: a plain TCP client gets no SNC byte and changes nothing; a self-signed certificate, a certificate from
  another CA, another cluster's name, an expired certificate, a certificate with two URI SANs, a wrong ALPN, and a
  wrong role are each refused with the named alert.
- The recorded reproducers rerun under TLS: forged `COMMIT` and `PREPARE` (QA 2 N3), forged Hello and WAL injection,
  forged lease frame, seed with an all-zero uuid, `MOVE EXPORT`, `PROMOTE` from a non-member; and
  `experiments/afr_r41_r45/f4_stray_connect.py` with handshake-less and handshake-stalling connections: the live link
  is never displaced.
- Start refusals: non-loopback bind without `--tls-dir`; key file readable by others; expired own certificate.
- Tampering (T2): flip a byte of a TLS record in flight (a proxy in the test): the connection closes and the
  protocol recovers as after a dropped connection, with no acknowledged write lost.
- The whole suite passes in a CI variant with TLS on for every process.
- Cost: section 9's measurements, limits fixed before the run.

## 14. Sources

- etcd transport security model: https://etcd.io/docs/v3.6/op-guide/security
- FoundationDB TLS: https://apple.github.io/foundationdb/tls.html
- MongoDB internal authentication: https://www.mongodb.com/docs/manual/core/security-internal-authentication/
- CockroachDB authentication: https://docs.cockroachlabs.com/docs/stable/authentication.md
- Redis TLS: https://redis.io/docs/latest/operate/oss_and_stack/management/security/encryption/
- PostgreSQL SASL and channel binding: https://postgresql.org/docs/current/sasl-authentication.html
- SPIFFE X.509-SVID: https://spiffe.io/docs/latest/spiffe-specs/x509-svid/
- RFC 8446 (TLS 1.3), sections 6.2 (alerts) and 8 (0-RTT replay): https://www.rfc-editor.org/rfc/rfc8446
- RFC 9257 (external PSK guidance): https://www.rfc-editor.org/rfc/rfc9257.html
- rustls features: https://docs.rs/rustls/latest/rustls/manual/_04_features/index.html
- Linux kernel TLS offload: https://kernel.org/doc/html/latest/networking/tls-offload.html

## 15. Decisions for cody

| ID | Decision | Recommendation |
|---|---|---|
| PA-1 | Answer AFR-D-07 with mutual TLS 1.3, one CA per cluster, URI names with roles, cluster name checked on the channel instead of in every message | **Yes** |
| PA-2 | Allow OpenSSL 3 as a C++ dependency (and rustls for the Rust lane when it gets networking) | **Yes**, at S1 |
| PA-3 | TLS mandatory off loopback, optional on loopback | **Yes**; revisit "always" after S3's cost numbers |
| PA-4 | Leave session-principal binding to AFR-D-05 | **Yes** |
| PA-5 | Implement S1-S3 in order, each its own PR and review | **Yes**, one slice at a time |
