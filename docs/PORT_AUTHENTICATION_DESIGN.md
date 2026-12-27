# Port authentication design (AFR-D-07)

Status: **ACCEPTED, revision 6.** cody said yes on 2026-12-15 22:30 UTC to PA-1..PA-6 as recommended (section 15),
with one-year leaf certificates, and to the OpenSSL policy of section 8; slice S1 is authorized (merged, PR #332).
cody said yes to S2 on 2026-12-16 11:58 UTC; merged as #344 (section 18). cody said yes to S3 on 2026-12-16 20:38 UTC (section 19); merged as #357 (`3b83346`, 2026-12-17).

Answers decision **AFR-D-07** (trust model, `docs/SNC_GUARANTEES.md` section 12) for the C++ reference and the
Rust lane, and is the mechanism behind guarantees AFR-G-40, G-41, G-63 and G-64. Ruling AFR-R-21 depends on it.

Evidence labels (`docs/ENGINEERING_PRINCIPLES.md`): **FACT** checked in this repository (source line, doc or run),
**EXT** a guarantee or statement of another system, from its primary source (section 14), **INF** an inference for
SNC, **HYP** unverified, to be measured or tested.

Revision 2 (2026-12-15) applies Duet's review of revision 1 at `f54e831`
(`investigations/duet/review-r41-r45-fixes` `1f3bc98`, `REVIEW_PR322.md`): F1 the dialer's check of the server
(5.3), F2 the pending-handshake eviction rule and #296 H1 (5.4, 10, 13), M1 Paxos acceptor verbs member-only (5.3),
M2 expiry warning while running (5.4), M3 leaf lifetime as decision PA-6 (5.5, 15), M4 handshakes off shard threads
(5.1). Revision 3 (2026-12-15) applies Codex's HOLD at `3c2d487` (PR #322 review): C1 expected peer identity
for quorum and replication dials (5.2, 5.3), C2 a fail-closed rollout matrix (5.7, 6, 12), C3 the H1 timing cases
reported apart, 10.1 reconciled with 5.3, expiry and CA rotation drain (5.4, 5.5). Each finding was checked against
the code before it was applied (section 16). Revision 4 applies Duet F3 at `46803f7` (`b5fa520`): the eviction
rule keeps today's busiest-address criterion and uses silence only within it (5.4, 10.2, 13). Revision 5 applies
Codex's HOLD at `5f6dbe3` (`docs/handoff/PR322_Codex_Review.md`): in TLS mode an uncovered channel is disabled
outright, loopback included, with a working startup profile per slice; slices S1 and S2 reordered so that S1
starts (5.7, 6, 12, 13); two wording fixes (5.3, 12). Revision 6 records the owner decisions (15), applies Codex's
PA-2 findings of 2026-12-15 22:00 UTC (the OpenSSL release policy in 8, RFC 9846 in place of RFC 8446) and the
deviations found while building S1 (5.4 alerts, 5.5 script synopsis, 17).

## 1. Recommendation in one paragraph

Put **mutual TLS 1.3** under every SNC TCP listener (client data, replication, seed, node link, admin, witness),
with **one private CA per cluster**. Each certificate carries exactly one URI name,
`snc://<cluster>/<role>/<name>`, with role `member`, `operator` or `client`. A peer that does not present a valid
certificate from the cluster's CA, for the right cluster and a role the port accepts, gets no byte of SNC protocol:
the connection ends in the handshake. In the other direction, every dialer requires the server it reaches to hold
a `member` certificate of its own cluster, and, where its configuration names the peer, that exact member name;
quorum votes are counted per verified name. No plaintext SNC byte leaves loopback on any channel, listener or dial,
and in TLS mode a channel the built slices do not cover yet is disabled outright, loopback included. Inside the TLS
stream every SNC frame stays byte for byte as it is today. A process runs in one of two modes: **TLS mode**
(`--tls-dir`), where every channel it opens is TLS, or **plaintext mode**, where it may listen on and dial loopback
only (CI, the R640 benchmarks).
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
| AFR-R-42 residual, #296 H1 | a Hello-less flood is bounded (4 pending, 1 s, #296), but a forged Hello still takes over; and silent connections from four or more addresses keep a reconnecting primary out (Duet H1: 0 of 4 relinks at 200 ms Hello delay; recorded UNRESOLVED under AFR-R-21) | `docs/REPLICATION.md:113-124`; `docs/SNC_GUARANTEES.md` R-42 |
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

1. **TLS 1.3 only**, no TLS 1.2 or earlier, no 0-RTT early data (EXT: RFC 9846 section 8, early data is replayable;
   INF: a replayed request must never reach a shard). No session tickets in the first slices (one fewer state to
   reason about; HYP: not needed for cost, see 9).
2. **Mutual**: both sides present a certificate and verify the other's chain to the cluster CA. A server that gets
   no client certificate ends the handshake. Both sides then check the other's name (5.3): the accepting side by the
   port's role table, the dialing side by requiring `member` of its own cluster.
3. **ALPN names the protocol**: `snc-client/1`, `snc-repl/3`, `snc-seed/1`, `snc-link/1`, `snc-admin/1`,
   `snc-witness/1`. ALPN is required on both ends: a ClientHello without ALPN, or with only another protocol, is
   refused by the server (`no_application_protocol`), and a ServerHello that selects none or another is refused by
   the client. A peer that dials the wrong port fails the handshake instead of sending frames the other side
   misparses. INF: cheap, supported by OpenSSL, rustls and Python `ssl`, and it puts a
   version on every handshake, which AFR-D-06 asks for.
4. **Frames unchanged.** Inside the stream, `ReqHeader` (48 bytes), `RespHeader`, replication `Hello` (64) and
   `HelloAck` (32), Paxos and admin lines are exactly today's bytes (`include/snc/wire.h`,
   `src/core/replication.h`). The Hello's space uuid, history, term and authority checks stay: they now guard against
   T3 mistakes, as G-64 intends.
5. **One mode per process.** `--tls-dir DIR` turns TLS on for every listener and every outgoing connection of that
   process. Without it the process may bind only loopback: start is refused (exit 2) when any bind or advertised
   address is non-loopback and `--tls-dir` is absent, extending the refusals of `docs/LISTENER_EXPOSURE.md` 2.2.
   Clients and `snc_ctl` take `--tls-dir` and `--cluster-name` too.
   There is no per-port switch, no plaintext port beside a TLS port, and no STARTTLS-style upgrade, so there is no
   downgrade path.
6. **Handshakes never run on a shard thread.** Each process accepts on its TLS listeners and completes handshakes on
   one non-shard thread, then hands the established connection to the code that owns it today (the shard's
   connection set, the replication receiver, the admin loop). Dialing side the same: an outgoing handshake that a
   shard needs runs off the shard thread. INF (Duet M4): the server's handshake crypto runs before it knows who the
   peer is, so on a shard thread a ClientHello flood would stall authenticated traffic on that shard; off it, a flood
   delays only new connections (section 10.2 item 7). Cost of the handoff is measured in S3 (section 9).

### 5.2 Identity: one URI name per certificate

Each certificate has exactly one URI Subject Alternative Name:

```
snc://<cluster>/<role>/<name>
cluster  [a-z0-9-]{1,63}         set per cluster; the same value as --cluster-name
role     member | operator | client
name     [a-z0-9._-]{1,63}       node, witness, operator or application name; for logs and the future audit trail
```

A certificate with zero or more than one URI SAN, another scheme, a malformed name or an unknown role is refused
(SPIFFE's rule, EXT). **A `member` name is unique within its cluster and stable across certificate renewal**: it
names one process identity, not one key. Nodes are `node-<NodeID>` (the NodeID the placement map already assigns);
witnesses and pair-mode nodes take the name the operator gives them, and that name appears next to their address
in every configuration that dials them (5.3). `snc_certs.sh` keeps the list of issued names in the CA directory and
refuses to issue an existing name to a new key unless `--renew NAME` is given. `member` covers `snc_server` nodes and `snc_witness` processes; `operator` covers `snc_ctl`,
the lab drivers and test harnesses; `client` covers applications. No CN matching. The certificate's DNS or IP SANs
are **not** checked: identity is the URI name and the CA, not the address (INF: nodes move between addresses in the
lab, and address checks add nothing against T1 once the CA is private; they would against a shared public CA, which
section 7 rules out).

### 5.3 Who is accepted where

**Accepting side.** Checked after the handshake, before any SNC byte is read:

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
| witness: Paxos acceptor messages (`PREPARE`, `ACCEPT`, `COMMIT`, `tools/paxos.h:128`) | yes | no | no |
| witness: every other verb (`PLACEMENT`, `LEASES`, HA verbs, `HEALTH`) | yes | yes | no |
| admin | yes | yes | no |

`member` on the admin port is needed because nodes ask each other `HEALTH` and `MOVE ROLE`
(FACT, `tools/snc_server.cpp:933`, `:1039`). This table is the coarse authorization of G-41 for the first slices:
per-verb authorization (for example `HEALTH` for anyone authenticated, `PROMOTE` for operators only) is a later
refinement and listed as open (section 11). On the **accepting side** no per-member name check is made on
replication or Paxos: an authenticated member that lies is a compromised member, out of contract (section 3); the
name is logged. Dials do check the expected name (below).

`operator` is needed on the witness port because `snc_ctl` drives `PLACEMENT` and `LEASES` there (FACT,
`tools/snc_ctl.cpp:3-34`). Acceptor messages are only ever sent witness to witness, so they take `member` only
(Duet M1): a leaked operator certificate can propose through a witness's normal verbs, as an operator may, but
cannot vote in Paxos or persist a forged `COMMIT`. The witness tells the two classes apart by the first word of the
line, already its dispatch key, and answers a refused acceptor message by closing the connection.

**Dialing side (Duet F1, Codex C1).** Every outgoing connection, of every process and every tool, requires the
server's certificate to chain to `DIR/ca.pem`, be valid now, name this process's `--cluster-name`, have role
`member`, and, where the configuration names whom it dials, carry exactly that expected name (the reference
identity of RFC 9525 section 6, EXT). Otherwise the dialer aborts the handshake (`bad_certificate`, or
`handshake_failure` for a wrong role or name, 5.4) and treats it as a failed connect. Every listener belongs to `snc_server`
or `snc_witness`, both members, so the role part costs nothing. FACT why it matters: the primary dials the standby (`Sender::start_connect`, `src/core/replication.cpp:373`) and counts
the standby's `HelloAck` and `Ack` positions as acknowledged. INF: with a chain-only check, an on-path party holding
any certificate of the CA, a `client` one included, could answer the primary as its standby, receive the WAL
stream and acknowledge records it never stored, so a failover would lose acknowledged writes. The same shape covers
a client dialing a node (forged answers), a node dialing a witness (forged Paxos replies) and `snc_ctl` dialing an
admin port.

Where the expected name comes from, in TLS mode:

| Dial | Expected server name | From |
|---|---|---|
| witness to witness (Paxos), node or `snc_ctl` to a witness | the name in that peer's entry, `NAME@HOST:PORT` | `--peers`, `--control`, `--leases` lists |
| node to node (links, admin `HEALTH` and `MOVE ROLE`, slot-move driver) | `node-<NodeID>` | placement map entry `NodeID@host:admin` |
| primary to standby (replication), standby to primary (seed) | the peer's name | the group's member in the map (`node-<NodeID>`); pair mode: `--replica NAME@HOST:PORT`, `--seed-from NAME@HOST:PORT` |
| witness watcher to a node's admin port | the node's name | `--group G=NAME@P:ADMIN,...` (pair mode `--primary`/`--standby` likewise) |
| client library to the client port | any `member` of the cluster | the client has no node identity to expect; a member answering for another is a compromised member |

In TLS mode a peer entry without a name is refused at start (exit 2), and so is a list that names the same peer
twice. **Quorum counting is by verified name, not by list position**: the proposer (FACT, `tools/paxos.h:452-457`
collects one reply per configured endpoint; `:285-297` counts promises and acceptances) credits a reply only when
the connection's verified name equals that entry's expected name, so two entries that alias one witness give one
credit at most, a valid member with the wrong name gives none, and a renewed certificate keeps the same voter.
INF: this stops T3 aliasing (one witness reachable at two configured addresses counted twice) and T2 rerouting
(an on-path party steering a dial to another genuine member), without assuming a dishonest member.

The **accepting side** of replication keeps today's binding and adds the role check. INF, justified: a standby
accepts a Hello only if its space uuid, history and term match its own (`src/core/replication.h` `Hello`), and every
group has its own space uuid, so a member of another group cannot replicate into it; within the group, the only
peers are the group's members, and a member that claims to be the primary falsely is a compromised member. The
standby logs the verified name of the primary that holds the link.

### 5.4 Refusal and failure semantics

- **Unauthenticated or wrong-cluster peer**: the handshake fails with a TLS alert (`certificate_required`,
  `bad_certificate`, `unknown_ca`, `certificate_expired`, `no_application_protocol`) and the connection closes.
  Nothing was read from it, so no state changed and nothing was disclosed (G-40's "an unauthenticated request changes
  no state"). The server logs once per peer address per minute: address, reason, and the presented URI name if any.
- **Authenticated, wrong role**: refused at the handshake and closed (EXT: RFC 9846 section 6, alerts). As built
  (S1), the alert is `handshake_failure` for a wrong role or name and `bad_certificate` for a wrong cluster or a
  malformed name: OpenSSL's verify callback offers no public way to choose `access_denied` (FACT, `src/net/tls.cpp`
  verify callback, `X509_V_ERR_APPLICATION_VERIFICATION`). The alert name is a diagnostic only; nothing is read or
  sent either way. In TLS 1.3 a client whose certificate the server refuses learns it at its first read. Clients report it as an
  authorization error, distinct from a network error.
- **Handshake deadline and pending cap**: a connection that has not finished its handshake is *pending*. Each
  listener keeps at most 4 pending connections, each for at most 1 s (FACT, today's replication receiver values,
  `Receiver::kMaxPending`, `kHelloNs`, `src/core/replication.h:309-310`). A pending connection never displaces an
  authenticated one. This turns R-42's "a forged Hello takes over" into "only a member's Hello can take over", and
  gives R-41's open item its missing split: an idle deadline can be strict for unauthenticated sockets without
  touching authenticated ones.
- **Which pending connection goes when the pool is full (Duet F2 and F3, #296 H1).** FACT: today the victim is the
  oldest pending connection of the address holding the most, counting the new connection's address
  (`Receiver::poll`, `src/core/replication.cpp:791-801`). That keeps one host from locking a reconnect out (Duet,
  `p42_byte_src.py` on main: one source, each connection sending one byte, primary relinked 4/4). But when every
  address holds one, the victim is simply the oldest, and a reconnecting primary that arrived before four silent
  strays is the one closed (Duet H1: 0 of 4 relinks with 4 or 8 stray sources at a 200 ms Hello delay). New rule,
  the same for every listener (and for the plain-TCP receiver, where "bytes" means Hello bytes):
  1. each pending connection records whether the peer has sent any byte;
  2. **busiest address first, as today**: count pending connections per address, counting the new connection's
     address too, and take the addresses with the highest count;
  3. **silence only breaks the choice within them**: among the pending connections of those addresses, close the
     oldest one that has sent nothing; if all of them have sent something, close the oldest of them, as today;
  4. the new connection is never the one closed, as today: it has had no chance to send.

  Rule order kept: `serve_pending` runs before `accept` (FACT, `src/core/replication.cpp:783`), so whatever a
  genuine dialer has already sent is read, and counted as bytes, before an eviction choice. Revision 3's rule
  ("if every pending connection has sent something, close the new connection") is withdrawn: Duet F3 showed it
  lets one host lock a reconnect out with one byte on each of four connections, which today's rule prevents.

  Every SNC dialer sends its first handshake bytes as soon as its connect completes (OpenSSL's first `SSL_connect`
  call writes the ClientHello; the plain-TCP primary writes its Hello the same way), so a genuine dialer stops being
  silent within one network round trip of the accept. Cases, reported apart (Codex C3):
  - **One source, silent or byte-sending**: its own connections are always the busiest, so later connects close
    its own older ones; a reconnect from another address is not touched. Closed today and kept (S1 test).
  - **Many sources, silent; reconnect's first bytes prompt, rest of the handshake slow**: INF, once its first bytes
    arrive the dialer is closed only after every silent connection of the tied addresses, so it survives while the
    strays stay silent. To be shown by the S1 test (section 13); not closed until then.
  - **Many sources, reconnect's first bytes delayed** (Duet's measured H1 case: the whole Hello withheld 200 ms):
    the dialer is silent like the strays and can still be closed. **Not closed; stays UNRESOLVED under AFR-R-21.**
    SNC's dialers do not withhold their first bytes, but a slow network, a stalled process or the first-bytes window
    itself can look the same, so nothing here proves the case away.
  - **Many sources, each sending a few bytes and then stalling** (a partial ClientHello): every connection has sent
    something, so the oldest goes, and a reconnect that is older than the strays is closed. **Not closed; stays
    UNRESOLVED under AFR-R-21** (section 10.2 item 7). Nothing in a pre-auth pool separates such peers from a slow
    genuine one; the firewall and G-45 remain the defence, as sshd's `MaxStartups` and PostgreSQL's
    `authentication_timeout` also leave it (prior art cited in AFR-R-42).
- **Own credentials bad at start** (missing, unreadable, key readable by group or others, certificate expired or
  not yet valid, key does not match certificate, URI name malformed or for another cluster): refuse to start,
  exit 2, with the file and reason. MongoDB's permission rule (EXT).
- **Expiry while running (Duet M2)**: `HEALTH` and `STATUS` report the days until this process's own certificate
  expires (`cert_days=N`), and the process logs a warning once a day while that is 30 or fewer. Validity is checked
  only at the handshake: **an expired certificate blocks new connections, but a connection established before the
  expiry keeps working past it** until either end closes it or restarts (10.2 item 3a). The process's own expired
  certificate is not reloaded (5.5): new connections fail on both sides until the files are replaced and the
  process restarted. INF: leaves issued on the same day expire together,
  so the whole cluster would lose its connections together; `snc_certs.sh issue` takes `--days` so an operator can
  stagger them, and the warning comes 30 days ahead.
- **Clocks**: certificate validity reads the wall clock. INF: a node whose clock is badly wrong refuses or is refused
  by peers, which is a liveness failure, never a safety one; consistent with G-46 (timing affects liveness only).
  Stated as an operator requirement: run NTP.
- **Mid-stream failure** (a TLS record that fails its integrity check, T2 tampering): the connection is closed, the
  same path as a dropped TCP connection today. Every protocol already treats a lost connection as covered network
  failure, so no new recovery rule is needed (INF; to be confirmed per protocol by the slice tests, section 13).

### 5.5 Key and certificate provisioning

A small script, `tools/snc_certs.sh`, wrapping the `openssl` command line (any OpenSSL 3; `OPENSSL` picks the binary):

```
snc_certs.sh ca     DIR CLUSTER                          # once, on the operator's machine: DIR/ca.key (0600), DIR/ca.pem
snc_certs.sh issue  DIR ROLE NAME [--days N] [--renew]   # writes DIR/NAME/ca.pem, cert.pem, key.pem (0600)
```

- Keys: ECDSA P-256. INF: supported by OpenSSL, rustls (webpki) and Python `ssl` alike; Ed25519 would also do, P-256
  has the widest client support.
- Lifetimes: CA 10 years; leaf certificates 1 year by default (`--days`), decision PA-6. INF: a shorter default
  (Duet M3 suggests 90 days) narrows the no-revocation window of 10.2 item 3, but without live reload every rotation
  is a process restart, which for a primary means a failover, four times a year per node. The recommendation is to
  keep 1 year until live reload exists and then shorten it.
- The CA key never goes to a node. A node's `--tls-dir` holds `ca.pem`, `cert.pem`, `key.pem`.
- **Rotation**: issue a new certificate, replace the files, restart the process (rolling, one node at a time; the
  old and new certificate are from the same CA, so the cluster keeps talking). No live reload in the first slices.
- **Revocation**: none in the first slices (no CRL, no OCSP), like CockroachDB's rotation-based guidance (EXT). To
  remove a principal before its certificate expires, rotate the CA (next item). Section 10 records the gap.
- **CA rotation**, three rolling phases; a process restart closes all of that process's connections:
  1. every process (nodes, witnesses, clients, tools) gets `ca.pem` = old CA + new CA, rolling restart;
  2. every principal gets a leaf from the new CA, except the one being removed, rolling restart;
  3. every process gets `ca.pem` = new CA only, rolling restart.

  Old trust is gone when the last process finishes phase 3. INF: every connection has a server end on a node or
  witness, and every node and witness restarts in phase 3 with only the new CA, so no connection authenticated by
  an old-CA certificate survives that point; during phase 3, processes not yet restarted still accept an old-CA
  leaf, which is the window a removed principal keeps. Clients not restarted in phase 3 lose their connections
  when their servers restart, and cannot reconnect until they hold the new CA.
- Test harnesses create a throwaway CA per run in their scratch directory and delete it with the rest (standing
  cleanup rule).

### 5.6 Wire-format and contract impact

- **Byte stream**: every port's bytes change (TLS records), so an old binary cannot talk to a TLS-enabled one. No SNC
  frame layout changes; G-49's byte specifications stay valid inside the stream.
- **On-disk**: none. No WAL, checkpoint, superblock or witness-state format changes.
- **Contracts**: G-40 moves from ABSENT to implementable; G-41, G-63, G-64 partly (section 10 table). No frozen
  contract (R2′, R9, D-06, Y-items) is touched. AFR-D-07 itself is an owner decision.

### 5.7 Every channel, and what happens to it (fail-closed rollout)

Rule (Codex C2): **no SNC byte goes to or comes from a non-loopback address in plaintext.** It is enforced at the
few places every connection passes, so it also covers destinations learned at run time (a placement map, a
`CLUSTER` reply, an `E_MOVED` refresh, a witness's `--group` list): FACT, the C++ connect paths are
`net::Client::connect` and `net::ClusterClient` (`src/net/client.cpp`, `cluster_client.cpp:41`), `ha::ask`
(`tools/ha.h`; used by the witness, Paxos, `snc_ctl` and the slot-move driver), `repl::Sender::start_connect`
(`src/core/replication.cpp:373`), the seed client (`src/core/seed.cpp`) and node links (`src/core/node_link.cpp`).

- **Without `--tls-dir`**: each of those refuses a non-loopback destination before sending (the connect fails with
  a named error), and every listener refuses a non-loopback bind (5.1 rule 5).
- **With `--tls-dir`**: each of those uses TLS for every destination, loopback included, and every listener is TLS.
  **A channel the built slices do not cover yet is disabled outright, loopback included** (Codex, review of
  `5f6dbe3`): its listener is not opened at all, a flag that would open it or configure a destination for it
  (`--port`, `--admin-port`, `--peer-admin`, and so on) refuses start (exit 2), and a destination learned at run
  time for it fails as a connect error. FACT: today the client listener is always constructed
  (`net::NetServer`, `tools/snc_server.cpp:1073`) and the admin listener only with `--admin-port` (`:1395`); in TLS
  mode before S3, `snc_server` does not construct the client listener. No mixed mode: nothing in TLS mode speaks
  plaintext, not even on loopback.

| Binary or tool | Listens | Dials | S1 (member and witness channels) | S2 (+ admin) | S3 (+ client) |
|---|---|---|---|---|---|
| `snc_server` | client, admin, seed, node link, replication | standby, seed source, node links, witnesses (`--leases`, `--witness`, `--control`), peer admin | TLS: replication, seed, node link, witness dials. Disabled: client listener (not opened), admin (`--admin-port`, `--peer-admin` refuse start) | + admin | + client |
| `snc_witness` | witness | witnesses (Paxos), node admin ports (HA watcher) | TLS: witness port, Paxos dials. Disabled: watching nodes (`--primary`, `--standby`, `--group` refuse start), so a TLS witness serves leases and placement only | + watching nodes over TLS admin | TLS |
| `snc_ctl`, slot-move driver | none | witnesses, node admin ports | TLS: witness verbs (`get`, `init`, `lease-authority`). Disabled: anything that dials an admin port (`move`) | TLS | TLS |
| C++ clients: `net::Client`, `ClusterClient`, `snc_load`, `net_bench` | none | client ports | disabled in TLS mode | disabled in TLS mode | TLS |
| `bench/lab/lab.py`, Python tests and harnesses | none (they launch processes) | admin, witness, client ports | plaintext mode (loopback) as today; the S1 TLS tests below | + admin over TLS (stdlib `ssl`) | + client |
| `tools/migrate.h` `AdminServer` (test only) | loopback admin | none | loopback only, as today | unchanged | unchanged |
| `snc_rs_server` (Rust, `rust/README.md`) | client and admin port, `--host` | none | **refuses any non-loopback `--host`** (no TLS); outside every secure deployment until the Rust lane adds rustls | same | same |
| Competitor baselines under `bench/` (PostgreSQL, Restate, Garnet) | their own | their own | out of scope: not SNC channels | | |

Witness channels are in S1, not S2 as revision 4 had it, because S1 would not start otherwise: FACT, a replicated
`snc_server` without `--control` takes its mint leases from the witnesses `--leases` names (`tools/snc_server.cpp`
header, lines 95-98) and needs `--lease-authority` from `snc_ctl lease-authority`, so a TLS pair needs the witness
channel and `snc_ctl`'s witness verbs from the start.

**Working startup profile per slice (positive cases):**

- **S1**: three `snc_witness` in TLS mode with `--leases` duty only (no node watching); `snc_ctl lease-authority`
  over TLS; a primary (`--replica NAME@HOST:PORT --leases NAME@...`) and a standby (`--standby`) in TLS mode with
  no `--port` and no `--admin-port`. Expected: all five start; the standby logs the primary's verified name holding
  the link; the primary reports the link live and takes a lease block; `/proc/net/tcp` shows only the replication,
  seed and witness listeners, no client or admin port. Data path: no network client exists in S1 TLS mode, so
  replicated data under TLS is exercised in process: FACT, `tests/test_replication.cpp`, `test_cluster.cpp` and
  `test_afr_r33.cpp` run engines in one process that replicate, seed and link over real TCP sockets
  (`replica_host = "127.0.0.1"`, `test_replication.cpp:71`), through the same `Sender`, `Receiver`, seed and node
  link code; S1 runs them with the TLS transport, and they must pass unchanged in substance.
- **S2**: as S1, plus `--admin-port` on both nodes and witnesses watching the pair (`--group G=NAME@...`) over TLS
  admin. Expected: `HEALTH` and `STATUS` over TLS from an operator certificate; SIGKILL the primary, the witnesses
  promote the standby by TLS `PROMOTE`, its term rises, the old primary restarted with `--rejoin` comes back as
  standby; `snc_ctl move` runs on a two-group `--control` cluster over TLS admin (no client data: slots with no
  objects, or objects created in an S2 in-process test).
- **S3**: everything, including the client port. The whole suite runs in a CI variant with every process in TLS
  mode (section 13).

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
- Between slices, TLS mode is a test and bring-up mode only: an uncovered channel is disabled in TLS mode, loopback
  included (5.7), so a deployment that needs clients waits for S3 and runs in plaintext mode, on loopback, until
  then. A process asked for an uncovered channel in TLS mode refuses to start rather than fall back.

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

- **C++ reference: OpenSSL, the newest patched 3.5 LTS release, built from upstream and linked statically**
  (decision PA-2, cody 2026-12-15 22:30 UTC, on Codex's PA-2 findings). Not the distribution's package: Ubuntu 24.04
  ships 3.0.13 with backported fixes, and that version string alone proves neither support nor exposure. As of
  2026-12-15 upstream lists 4.1.1 as the newest release and 3.5.10 as the current 3.5 LTS patch (FACT, upstream
  release tags); S1 pins 3.5.10 with its SHA-256 in `tools/build_openssl.sh`, which CI runs (cached by the script's
  content) before every C++ build. Apache 2.0 licence. Rules: every run of the script, a cache hit included, fails
  if upstream has a newer 3.5 tag or an advisory in OpenSSL's `release-metadata` (`secjson/`, the source of
  openssl-library.org's vulnerability pages) covers the pin or that metadata is missing or unusable (fewer than 100
  CVE files, fewer version ranges than files, or no range on the pin's release line; `test_build_openssl`), logs the date of that check, and verifies the installed
  `libssl.a`, `libcrypto.a` and `bin/openssl` against the hashes recorded when they were built and the pinned version
  string; bump the pin when it fails; each binary prints the linked library and its providers (`snc_server --versions`, the startup
  log), and `bench/manifest.sh` records it; a fix counts only after a rebuild and restart. A move to 4.x is its own
  evaluated change. An advisory can precede its fixed release by weeks (2026-12-22: CVE-2026-120664 and
  CVE-2026-95690, fixed in 3.5.11, scheduled 2027-01-26): only cody can approve listing such an ID in `WAIVED`, with a
  reason it does not reach SNC and an expiry, after which it fails again; the bump to the fixed release removes it.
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
| CPU per handshake, and the handoff of an established connection from the handshake thread to its shard (5.1 rule 6) | a few hundred microseconds per handshake (ECDHE plus a signature each way); the handoff once per connection | handshakes per second the handshake thread sustains, stated; new-connection latency under a ClientHello flood, stated; zero shard-thread stall from handshakes |
| memory per TLS connection | tens of KiB per session | stated in the slice, counted against R-41's per-connection bound |

If the client-path limit fails, the first lever is kTLS (the kernel record layer, EXT), which OpenSSL 3 can enable;
the second is larger records per write. Both are measured changes of their own, not part of the first slices.

## 10. What it closes, and what it does not (disprove the design)

### 10.1 Closes (once its slice is implemented and tested)

| Limit | Result | Against |
|---|---|---|
| forged `COMMIT` / `PREPARE` / `ACCEPT` (R-21 item 4) | refused: acceptor messages need a `member` certificate (5.3); operators reach only non-acceptor witness verbs | T1, T2, a leaked operator certificate |
| one witness counted twice through two configured addresses, or a dial steered to another member | no quorum credit without the expected verified name (5.3) | T2, T3 |
| forged Hello, receiver takeover, WAL injection (R-21 item 5) | refused: replication accepts members only, and TLS protects every later record | T1, T2 |
| forged lease frame (R-29 forgery part) | refused, same reason | T1, T2 |
| `PROMOTE` by a stranger (item 3) | refused: admin needs member or operator | T1, T2 |
| seed checkpoint disclosure (item 6, G-63) | seed port is `member` only; encrypted on the wire | T1, T2 |
| `MOVE HAVE` / `EXPORT` disclosure (item 6, G-63) | admin port needs `member` or `operator`: refused to clients and strangers; an operator may read object payloads, as G-41 allows an authorized principal | T1, T2 |
| G-05: authority from `HEALTH`-learnable values | those values no longer suffice; the certificate is required | T1 |
| R-42 residual "forged Hello takes over" | closed; a Hello now needs a member | T1 |
| #296 H1, prompt first bytes: silent connections from 4+ addresses close a reconnecting primary that has already sent its first handshake bytes | expected closed by the eviction rule (5.4), pending the S1 test; the delayed-first-byte case and byte-sending stalls from many addresses stay open (10.2 item 7); one byte-sending source is held off as today | T1 |
| a client, operator or foreign-cluster certificate posing as a standby, node or witness to a dialer | refused by the dialer's `member` check (5.3) | T2 with a leaked non-member certificate |
| cross-cluster mistakes (G-64 for T3) | refused by the cluster name in the URI and by ALPN | T3 |
| N4 lineage check over the admin port | the relayed value now comes from an authenticated operator or member | T1 |

### 10.2 Does not stop (attacks and limits that remain)

1. **A compromised member or a stolen member key** can do everything a member can: forge `COMMIT`, inject WAL,
   `PROMOTE`. Out of contract by SNC_GUARANTEES 1.2. Byzantine tolerance is not offered.
2. **Theft of the CA key** lets the thief mint any principal. Keep it off the nodes; nothing in SNC can detect this.
3. **No revocation.** A decommissioned node, a leaked operator certificate or a fired application keeps access until
   its certificate expires or the CA is rotated (5.5). One-year default lifetime makes that window long; shorter
   lifetimes or a deny list are later options.
3a. **Connections outlive certificate validity.** Expiry and CA rotation act only at the next handshake (5.4,
   5.5); a connection established with a certificate that later expires, or whose CA is being removed, lasts until
   an end closes it or restarts. Closing a connection when the peer certificate's `notAfter` passes is a later
   option.
4. **Loopback without TLS.** Any local user or process on the host still reaches every loopback port, as today
   (`docs/LISTENER_EXPOSURE.md` 6). Passing `--tls-dir` on loopback closes it; making that the default is a choice
   for later, because it would touch every benchmark card.
5. **An authenticated client acting as another client's session**: `client_id` is still caller-chosen (G-23, G-65
   open item). Binding sessions to the principal changes the session record, an on-disk format item; it belongs to
   AFR-D-05 (server-issued SessionID), not here.
6. **Coarse authorization.** Any operator can do every admin verb and every non-acceptor witness verb (`PLACEMENT
   CAS`, `LEASES TAKE`, HA verbs); any client can call every op on every object. G-41's per-verb and G-44's audit
   trail are not delivered.
7. **Pre-authentication denial of service.** The server computes its key share and signature before it knows who the
   client is, so a handshake flood costs CPU on the handshake thread (not on shards, 5.1 rule 6) and delays new
   connections. Connections from many addresses that each send a few bytes and then stall are, once the pool is
   full, closed oldest first like a genuine reconnect, so while such a flood runs a reconnecting primary may stay
   out. A reconnect whose first bytes are delayed is closed by silent strays from many addresses (5.4). **#296 H1
   stays UNRESOLVED under AFR-R-21 for both of these**; one source (silent or not) is held off as today, and the
   many-source prompt-first-bytes case is expected closed, pending S1's test. G-45 and the firewall are the defence.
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
14. **An operator tool on a member's or witness's host shares the receiving listener's 4 pending-handshake slots**,
    which all configured source addresses share (5.4; the 4-per-source cap applies only to unknown addresses). If
    the receiving node's handshake thread falls behind, for example on an overloaded host during a failover, a
    one-shot TLS admin ask from that host can be closed with no reply. No reply can also mean the request was sent
    and its outcome is unknown. Retry reads and explicitly retry-safe operations; for any other command (a move,
    an abort), check the resulting state before deciding whether to retry. Dialing from an unconfigured address
    avoids the contention but cannot settle an earlier unknown outcome. Measured (2026-12-21, ci-flakes OPEN_ITEMS,
    PRs 536 and 539): 0 of about 7,800 such asks were lost in real failovers at up to 4 CPU burners on 4 CPUs;
    losses appeared only at about 10x CPU oversubscription. No separate operator slots (coordinator decision). A
    client-side redial is not offered: in TLS 1.3 the client often completes its handshake before the server has
    read its Finished, so a client cannot tell "closed during the handshake" from "closed after the request was
    sent".

## 11. Out of scope

Per-verb authorization and capability tokens (G-41 refinement); the audit trail (G-44); session-principal binding
(AFR-D-05); certificate revocation lists, OCSP, live reload, session resumption; human user passwords; encryption at
rest; multi-tenant isolation; the networking OS. The witness's validation of placement values (G-39) is a separate
item: authentication does not make a member's value well-formed.

## 12. Proposed slices (each needs cody's yes)

1. **S1 member and witness channels**: replication, seed, node links, the witness port (role table with the
   acceptor-verb split, expected names in `--peers`, `--control`, `--leases`, quorum counting by verified name) and
   `snc_ctl`'s witness verbs; the loopback-only rule for every plaintext connect path and the TLS-mode disabling of
   5.7 (client listener not opened, admin refused); the `snc_rs_server` non-loopback refusal; `--tls-dir`,
   `--cluster-name`, the start refusals, the cert script, the handshake thread, the dialer's `member` and name
   checks, and the pending pool with the new eviction rule (5.4), which S1 also applies to today's plain-TCP
   receiver. Closes items 4, 5, 6 (seed), the R-29 forgery and the one-source flood (kept from today). For #296 H1
   it covers only the many-source **prompt-first-byte** case, and only once S1's test shows it (5.4); the
   delayed-first-byte and byte-stall cases stay UNRESOLVED.
2. **S2 admin channel**: admin port of nodes, the witness watcher's admin dials, `snc_ctl` and the slot-move
   driver's admin dials, `--group` expected names. Closes items 3, 6 (`MOVE`), and the N4 dependency.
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
- **One byte-sending source (Duet F3)**, S1: one address keeps four connections pending, each having sent one byte
  (`p42_byte_src.py` shape, which passes on today's main); the primary reconnects from another address, with its
  Hello at once and with it delayed 200 ms: it must relink in every round, plain TCP and TLS. Negative mutation:
  revision 3's "close the new connection when all have sent bytes" must fail it.
- **Reconnect under a stray flood (#296 H1)**, S1: the standby's live link is dropped and the primary reconnects
  while 4, and then 8, distinct source addresses keep silent connections pending (Duet's `r42_delayed_hello.py`
  shape, run for plain TCP and TLS). The reconnect sends its first handshake bytes at once and the rest after 200 ms
  (plain TCP: the first bytes of the Hello, then the remainder; TLS: the ClientHello, then the client's second
  flight), which is how a slow handshake looks from SNC's own dialers: the primary must relink in every round. The
  run with the whole Hello withheld for 200 ms is kept as a separate result, reported as the open H1 case of 5.4;
  its outcome changes no verdict. The same
  run with strays that send a partial ClientHello and stall records the outcome as the stated limit (10.2 item 7),
  not as a pass. Negative mutation: restore "oldest of the busiest address" and the silent case must fail.
- **Dialer checks (F1)**, every dialer (primary to standby, node to node link, node and `snc_ctl` to witness and
  admin, client libraries to the client port): a server presenting a `client` certificate, an `operator`
  certificate, a `member` certificate of another `--cluster-name`, and a certificate of another CA is each refused
  by the dialer, and nothing is sent or counted (the primary acknowledges no record from such a standby).
- **Expected identity (C1)**: a valid same-cluster `member` with the wrong name answering a configured witness
  entry gives no promise or acceptance credit; two `--peers` entries that alias one witness are refused at start
  when they repeat a name, and when they name two different names one of them fails the dial's name check, so the
  quorum counts that witness once; a proposal needing a majority of 3 does not succeed with one real witness listed
  twice. Replication: a primary dialing a standby address that answers with another member's certificate refuses
  it and counts no acknowledgement. Renewal: a witness restarted with a renewed certificate of the same name keeps
  its vote.
- **Fail-closed rollout (C2)**, every slice: for each row of 5.7, a non-loopback destination without TLS mode fails
  before any byte is sent (checked with a listener that records bytes received); in TLS mode, a channel the slice
  does not cover refuses start or fails the connect; a run-time destination from a `CLUSTER` reply or a map is
  covered; `snc_rs_server --host` non-loopback refuses to start. Missing ALPN and wrong ALPN are each refused, by the
  server and by the client.
- **Witness acceptor verbs (M1)**: `PREPARE`, `ACCEPT` and `COMMIT` from an `operator` certificate are refused and
  change no witness state; `PLACEMENT GET` from the same certificate is answered.
- **Expiry (M2, C3)**: `HEALTH` shows `cert_days`; a certificate within 30 days logs the daily warning; with a
  short-lived test certificate, a connection established before `notAfter` stays up after it and a new one is
  refused (the documented 10.2 item 3a behaviour). CA rotation: after phase 3 on every process, an old-CA leaf is
  refused everywhere and no connection made with one remains.
- **Shard threads (M4)**, S3: a ClientHello flood on a client port does not raise authenticated clients' p99 on that
  shard beyond the section 9 limit.
- Start refusals: non-loopback bind without `--tls-dir`; key file readable by others; expired own certificate.
- **Startup per slice, positive and negative together**: the slice's profile of 5.7 starts and shows the expected
  state (S1: link live, lease block taken, only the covered listeners open; S2: failover by TLS `PROMOTE`, `snc_ctl
  move` over TLS; S3: the whole suite in TLS mode). Next to it, in TLS mode, every uncovered channel of that slice
  is refused: S1 `--port`, `--admin-port`, `--peer-admin`, a witness with `--group`, `snc_ctl move`, a C++ client;
  S2 `--port` and a C++ client; and `/proc/net/tcp` shows no client listener in S1 and S2 TLS mode, loopback
  included.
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
- RFC 9846 (TLS 1.3, obsoletes RFC 8446), sections 6 (alerts) and 8 (0-RTT and anti-replay):
  https://www.rfc-editor.org/info/rfc9846
- OpenSSL releases and support: https://openssl-library.org/source/
- RFC 9257 (external PSK guidance): https://www.rfc-editor.org/rfc/rfc9257.html
- RFC 9525 (Service Identity in TLS), section 6 "Verifying Service Identity": the client builds its reference
  identifiers from its own configuration, independently of what the server presents: https://www.rfc-editor.org/rfc/rfc9525.html
- rustls features: https://docs.rs/rustls/latest/rustls/manual/_04_features/index.html
- Linux kernel TLS offload: https://kernel.org/doc/html/latest/networking/tls-offload.html

## 15. Decisions for cody

| ID | Decision | Recommendation |
|---|---|---|
| PA-1 | Answer AFR-D-07 with mutual TLS 1.3, one CA per cluster, URI names with roles, cluster name checked on the channel instead of in every message, dialers checking the expected member name, quorum credit by verified name | **Yes** |
| PA-2 | Allow OpenSSL 3 as a C++ dependency (and rustls for the Rust lane when it gets networking) | **Yes**, at S1 |
| PA-3 | No plaintext SNC byte off loopback, for listeners and for every dial including run-time destinations (5.7); plaintext mode allowed on loopback only; in TLS mode every channel is TLS and uncovered channels are disabled | **Yes**; revisit "always" after S3's cost numbers |
| PA-4 | Leave session-principal binding to AFR-D-05 | **Yes** |
| PA-5 | Implement S1-S3 in order, each its own PR and review | **Yes**, one slice at a time |
| PA-6 | Default leaf certificate lifetime (5.5) | **1 year** until live reload exists; then shorten (Duet suggests 90 days) |

**Decided 2026-12-15 22:30 UTC: cody "Yes" to all six as recommended, with one-year certificates (PA-6), and PA-2
narrowed to the newest patched upstream 3.5 LTS with per-build rechecks (section 8).** S1 authorized; S2 and S3 each
need a separate yes.

## 16. Review record

| Item | Source | Checked | Disposition |
|---|---|---|---|
| F1 dialer does not check the server | Duet `1f3bc98` | FACT: primary dials the standby, `replication.cpp:373`; counts its acks | applied: 5.3 dialing side, 5.1 rule 2, 13 |
| F2 #296 H1 not closed | Duet `1f3bc98` | FACT: victim = oldest of busiest address, `replication.cpp:791-801`; H1 recorded UNRESOLVED in SNC_GUARANTEES R-42 | applied (a): eviction rule 5.4, test 13. Self-check while writing it: Duet's run withholds the whole Hello for 200 ms, and under the new rule such a dialer is silent like the strays and can still be closed; the rule protects dialers that send first bytes at once, which SNC's do, so the test sends first bytes at once and delays the rest, and keeps the withheld-Hello run as a recorded limit. Residual for byte-sending stalls kept open in 10.2 item 7 |
| M1 operator can send Paxos `COMMIT` | Duet `1f3bc98` | FACT: `snc_ctl` uses `PLACEMENT`/`LEASES` on witnesses, so `operator` stays for those | applied: acceptor verbs member-only (5.3) |
| M2 expiry warning only at start | Duet `1f3bc98` | design text | applied: `cert_days` in HEALTH/STATUS, daily log (5.4) |
| M3 one-year lifetime | Duet `1f3bc98` | design text | decision PA-6, recommendation kept with reason (5.5) |
| M4 handshake CPU on shard threads | Duet `1f3bc98` | FACT: client port accepts on shard threads (`src/net/conn_set.cpp`) | applied: handshakes off shard threads from S1 (5.1 rule 6) |
| C1 expected peer identity for quorum and replication | Codex HOLD at `3c2d487` | FACT: `paxos.h:452-457` one reply per configured endpoint, `:285-297` counts them; witness peers are positional (`snc_witness.cpp:591-650`), so aliasing is possible | applied: unique stable member names, `NAME@HOST:PORT` entries, credit by verified name, standby-side binding justified (5.2, 5.3), tests (13) |
| C2 fail-closed rollout | Codex | FACT: connect paths listed in 5.7; `snc_rs_server` has `--host` and no TLS (`rust/README.md`) | applied: 5.7 rule and matrix, missing ALPN (5.1 rule 3), migration note (6), slices (12), tests (13) |
| F3 rev 3 eviction lets one host lock out a reconnect | Duet `b5fa520` (`p42_byte_src.py`, 4/4 relinks on main) | FACT: `replication.cpp:791-801` counts the new connection's address; rev 3 rule 3 refused the newcomer when all pending had sent bytes, which a single host can arrange; `serve_pending` before `accept` at `:783` | applied (rev 4): busiest address first as today, silence only within it, newcomer never closed (a small departure from Duet's wording, which refused the newcomer when its own address is busiest: keeping today's "close that address's oldest" lets a primary's fresh reconnect replace its own stalled attempt); test 13 with mutation; 10.2 item 7 restated. Codex's C1-C3 untouched: H1 cases still reported apart, delayed-first-byte and byte-sending many-source cases stay UNRESOLVED |
| C2 rollout: rev 4 let S1 run with loopback admin and client ports, contradicting the TLS-mode refusals; S2 lacked client TLS | Codex HOLD at `5f6dbe3` (`PR322_Codex_Review.md`) | FACT: `NetServer` always constructed (`snc_server.cpp:1073`), admin optional (`:1395`); a replicated node without `--control` needs `--leases` witnesses (`snc_server.cpp:95-98`), so rev 4's S1 (no witness) could not start a TLS pair | applied (rev 5), coordinator's design decision taking Codex's recommendation: uncovered channels disabled outright in TLS mode, loopback included, client listener not constructed until S3; witness channels moved into S1 so S1 starts; startup profile per slice (5.7), positive and negative startup tests (13), aligned in 1, 6, 12. Wording: 5.3 name check qualified as accept side only; 12 H1 claim limited to the prompt-first-byte case pending S1 evidence |
| C3 H1 overstated; 10.1 vs 5.3; expiry; CA rotation | Codex | design text | applied: two timing cases apart, delayed-first-byte UNRESOLVED (5.4, 10); 10.1 Paxos row member-only and MOVE rows split; expiry wording (5.4, 10.2 item 3a); CA rotation phases (5.5) |

## 17. As built: slice S1

What S1 implements and where it departs from the text above; the PR carries the test record.

- Code: `include/snc/tls.h`, `src/net/tls.cpp` (contexts, URI name check, ALPN callbacks, the handshake thread, the
  fd-indexed connection table, the pending pool `tls::Acceptor` and the eviction rule `tls::victim`); wired into
  replication, seed, node links, `ha::ask` (witness, Paxos, `snc_ctl`), `snc_witness`, `snc_ctl` and `snc_server`.
  Certificates: `tools/snc_certs.sh`. OpenSSL: `tools/build_openssl.sh`.
- Expected names come from `NAME@HOST:PORT` in `--peers`, `--leases`, `--witness`, `--control`, `--replica-of` and
  `--seed-from`, and from `name@` members of `--cluster` (the placement map names nodes `node-<NodeID>`). `ha::ask`
  in TLS mode dials only registered addresses.
- Alerts: 5.4 above (`handshake_failure` instead of `access_denied`).
- The pending pool's rule applies to the witness, seed and node link listeners and to the replication receiver, in
  both modes. The process test of the stray flood relinks under 8 silent sources and one byte-sending source, plain
  and TLS; that run also passes under the old rule, because SNC's dialers send their first bytes at once. A8's
  delayed runs go through a proxy: in TLS it passes the whole ClientHello at once and the client's second flight
  200 ms later (section 13), in plain TCP the Hello's first byte at once and the rest later, each under 4 and 8 silent
  sources and under 8 silent sources plus the byte-sending one. All relink under the new rule; the runs without the
  byte-sending source fail under the old one (oldest of the busiest address), plain and TLS, 8 of 8 (mutation run;
  with it the old rule relinked 3 of 4). `test_tls`
  holds the rule too. Recorded as limits, not required: a partial ClientHello (one byte, then 200 ms) relinked; a
  withheld Hello or ClientHello (nothing for 200 ms) did not relink in 10 s under 8 silent sources, plain and TLS,
  since such a dialer is silent like the strays. Those cases stay UNRESOLVED (5.4).
- Pending output: TLS ciphertext the socket did not take stays queued per connection; node links, the witness and
  HA clients drive it on every poll, as plain TCP's unsent bytes are (`tls::pending`, `tls::flush`; `test_tls`
  holds it with a small buffer and a paused reader). Replication flushes it in each poll's read.
- Endpoint names: one address may carry one name per channel, and one name one address; `--peers`, `--leases`,
  `--witness` and `--control` refuse a conflict at start (A5).
- `cert_days` is in the witness's `HEALTH`; the node's `HEALTH` and `STATUS` are on the admin port, which S1 keeps
  off in TLS mode, so the node logs it at start and daily within 30 days. In-process TLS: `test_replication`,
  `test_afr_r33` and `test_tls` also run under `tests/tls_variant.sh`. `test_cluster` stays plaintext: it uses
  network clients, which TLS mode disables until S3.


## 18. As built: slice S2

What S2 adds to S1 and where it departs from the text above; the PR carries the test record.

- Admin port: `tools/admin_loop.h` hands every accepted connection to a `tls::Acceptor` (channel `ADMIN`, `member`
  and `operator`, 5.3) and admits what it hands back at once, one accept at a time. Limits: plaintext mode hands a
  connection on as it is accepted, so the half-read set's 256 (`kHalfMax`, oldest evicted) bounds the accepted
  sockets as before S2; TLS mode adds at most 4 pending handshakes (`kMaxPending`, the 5.4 eviction rule, which
  runs in TLS mode only) from known addresses plus 4 from others, and a 1 s handshake limit, then the same 256. B5 holds the plaintext bound (Codex HOLD on
  `e786873`: the first S2 head staged every accepted socket before admitting any).
  A connection joins the half-read set only after its handshake, and reads, writes and closes go through
  `tls::recv`, `tls::send` and `tls::close`. A reply counts as sent only once no ciphertext is owed. Kept
  connections (K0) are off in TLS mode on the server too, as they already were on the client. `HEALTH` carries
  `cert_days` in TLS mode.
- Expected names on admin dials (`ha::expect`): the placement map's nodes as `node-<NodeID>`, registered on every
  map read (`control::get`, `control::sync`, and at node start), so the slot-move driver, `snc_ctl move` and
  `backfill`, and the node's own `--adopt-role` checks dial only the named node. `--rejoin` takes
  `STANDBY_PORT,NAME@HOST:ADMIN,NAME@HOST:SEED`, checked whole (both endpoints, both names) before anything touches the
  data directory (A5), and `snc_witness` takes `--primary`, `--standby` and `--group`
  entries as `NAME@HOST:ADMIN`. In TLS mode a missing name, an invalid one, or a conflict with another channel's
  entry refuses start (A5). `--peer-admin` (5.7) has no flag of its own: the peer admin address is the one inside
  `--rejoin`.
- Still off in TLS mode: `--port` (start refused) and the C++ clients. No client listener opens (B1 checks the
  listening ports).
- Handshake slots by source (Duet F1, Codex HOLD on `5e4f78f`): with one 4-slot pool, silent TCP from eight
  addresses (about 11,000 connections/s) evicted the witnesses' handshakes and forced a false failover at the default
  `--failover-ms 1000`. `tls::Acceptor` now keeps two pools of 4, one for addresses some `tls::expect` entry names
  (witnesses, `--control`/`--leases` members, the peer, the map's nodes) and one for every other address; the 5.4 rule
  runs inside each. Strangers can no longer evict a configured peer's handshake; the failure-detection settings are
  unchanged. This covers every `Acceptor` (S1's member channels too). It assumes a peer dials from the address it is
  configured at; a host whose outgoing source address differs falls in the other pool. Results, Duet's p45 at
  `--failover-ms 1000`, 20 s each: before (Duet), idle flood 2 of 2 runs false failover; after, idle 3 of 3 and ClientHello
  2 of 2 with term 0 and no fencing; operator `HEALTH` from 127.0.0.1 answered 206 of 206 in each run.
  Operator availability, reported apart: an operator at an address the node does not know shares the strangers'
  pool and is mostly locked out while the flood lasts (p45 with the operator at 127.0.0.10: control 207/0, idle
  flood 24 answered / 343 missed, ClientHello flood 87/225; B6 5 to 8 of 20). Restoring it needs either a per-source
  limit that an attacker with many addresses defeats, or rate limits in front of the port (firewall, section 10.2).
  Prior art: reserved capacity for privileged callers, as PostgreSQL's `superuser_reserved_connections` and
  `reserved_connections` (https://www.postgresql.org/docs/current/runtime-config-connection.html) and Kubernetes
  API Priority and Fairness's separate priority levels for system traffic
  (https://kubernetes.io/docs/concepts/cluster-administration/flow-control/); unauthenticated-connection caps as
  OpenSSH `MaxStartups` and `PerSourceMaxStartups` (sshd_config(5)). Ours keys the reservation on the configured
  address, because the role is only known after the handshake the flood blocks.
  Limits kept at merge (Duet L1-L3): a flood from a peer's own source address (same host or NAT) lands in the
  protected pool (in Duet's two 20 s runs it halved operator answers without a failover); `tls::expect` entries are
  never removed, so an address once registered stays protected for the life of the process; and the operator
  lockout above.
- Found and fixed: the threads `tls.cpp` starts (the handshake thread and the expiry warning, the latter created in
  `tls::init` before `snc_server` blocks its signals) could take a process-directed `SIGUSR1` or `SIGTERM`. A
  `PROMOTE` (SIGUSR1 to the process) then ended the standby instead of promoting it. Both threads now start with
  every signal blocked. In S1 the same race applied to `SIGTERM`; no test caught it.
- Found and fixed: a TLS admin request waited about 40 ms for Nagle and the delayed ACK after the client's Finished.
  `ha::ask` sets `TCP_NODELAY`. A client that does not (the Python tests) still pays it.
- Tests: `tests/test_port_auth_admin.py` B1 (the S2 profile: TLS witnesses watch a TLS pair; `HEALTH` and `STATUS`
  for an operator, the admin refusals of section 13, `PROMOTE` and `MOVE EXPORT` from a client refused; SIGKILL,
  failover by TLS `PROMOTE` to term 1, the old primary back by `--rejoin` as a standby linked from the new primary),
  B2 (the witness watcher and a rejoining node send nothing to an admin port answered by an operator, client,
  other-cluster or wrongly named certificate), B3 (`snc_ctl move` on a two-group TLS `--control` cluster: DONE, slots
  without objects), B4 (the driver sends nothing to a map node answered by another member's name), B5 (plaintext
  admission bound under a 450-descriptor limit), B6 (silent flood from 127.0.0.2-9 on the primary's admin port: term
  0, no failover, `HEALTH` from the witnesses' address with no gap over 0.6 s; control: SIGKILL the primary with
  both admin ports flooded, promotion to term 1 and rejoin as standby). With the two pools merged B6 fails 2 of 2. `test_port_auth` A5 drops the S1 admin refusals and adds the S2
  name refusals and four malformed `--rejoin` seeds with the data directory unchanged.
- Not covered by S2: per-verb authorization (`PROMOTE` is open to any member or operator, section 11); kept admin
  connections in TLS mode; a moved slot holding objects over TLS (no TLS data client until S3).

## 19. As built: slice S3

What S3 adds and where it departs from the text above; the PR carries the test record.

- Client port: `ConnSet` hands each accepted connection to a `tls::Acceptor` (channel `CLIENT`, `client` and
  `operator`; a member certificate is refused) and registers it once the handshake thread hands it back; recv, send
  and close go through `tls::recv`, `tls::send`, `tls::close`, and a connection is idle only when no ciphertext is
  owed. In TLS mode `snc_server` opens the client port only when `--port` is given or the map names one, so a TLS
  node without either opens no client listener (as in S1 and S2).
- C++ clients: `net::dial` (client library, `ClusterClient`'s map fetch, `net_bench`, `snc_load`) checks that the
  server is a member of the cluster, any name. `net_bench` and `snc_load` take `--tls-dir` and `--cluster-name`
  together, with a client or operator certificate.
- Found and fixed (M4): the handshake thread starts on the first accept, from shard 0, and inherited shard 0's CPU.
  Under a ClientHello flood it took that CPU from the shard: established clients fell to about 0.2x throughput with
  p99 about 10 ms. Threads `tls.cpp` starts now take the CPUs the process had at `tls::init`, less every CPU a thread
  of the process is pinned to alone (the shards), unless that leaves none; a failed affinity call is logged. A shard
  accepts at most 16 connections a poll. A mitigation, not M4's closure (Codex B3 on `85783cc`). C1 checks that no
  thread shares a shard's CPU.
- Found and fixed (Codex B2 on `85783cc`): `net::Client` sent one `tls::send` (at most 64 KiB) a poll and waited
  for answers only, so with more queued and no answer due it sent 64 KiB per poll timeout (reproduced: 327,680 of
  4,192,000 bytes in 10 s against a server that reads slowly and never answers). It now sends until the socket is
  full and waits for `EPOLLOUT` while anything is owed (`test_tls_write`, TLS variant).
- Found and fixed (Duet F1 on `85783cc`): every client shared the strangers' 4 handshake slots, so under a flood from
  127.0.0.2-9 new clients got in 17 of 191 times. The strangers' pool is now 64 (`kMaxStrangers`) with at most 4 per
  address (`kPerSource`; a fifth evicts that address's own oldest). Duet's probe after: 26 of 26 and 27 of 27 (8
  addresses), 26 of 26 (32 addresses), 26 of 26 (one address). C5 checks 20 of 20 new clients under the 8-address
  flood; with the old pool it gets 5 of 20. Prior art: OpenSSH `PerSourceMaxStartups` (sshd_config(5)) and nginx
  `limit_conn` keyed on the client address (https://nginx.org/en/docs/http/ngx_http_limit_conn_module.html). It
  covers the admin port's strangers (L3) too. LIMIT, for cody: enough addresses fill the pool again. Duet at `bdf5409`:
  new clients got in 26/26, 24/24 and 22/22 under floods from 8, 24 and 32 addresses, but 4 of 1,275 and 3 of 1,375
  from 64 and 2 of 1,224 from 128 (plain server under 64: 27/27); the threshold on that host is between 32 and 64.
  These hold for that host, those address counts and that flood only. Within them, admission held up to 32 flooding
  sources; from 64, new clients at unknown addresses were mostly locked out while the flood lasted. Established
  connections kept running and configured peers use their own pool of 4, which a flood from those peers' own
  addresses can still fill: this is not DoS immunity. The pool is not
  grown again: any finite pool falls to enough sources times the per-source cap. Defence beyond it belongs to the
  network layer, rate limits per source in front of the port (nftables meters,
  https://wiki.nftables.org/wiki-nftables/index.php/Meters; section 10.2).
- Cost, dev VM (4 vCPU; server on CPUs 0-1, `net_bench` on 2, script and flood on 3; 5 reps of 10 s, durable
  deposits, depth 12; medians). Before the review fixes (`bench/results/tls-cost-devvm-20261216`): TLS vs plain
  0.93x throughput, 1.05x p99; under the flood (silent TCP and ClientHellos from 127.0.0.2-9, about 9,000
  connections/s) TLS vs plain under the same flood 0.77x, 3.1x p99. After them (`bench/results/tls-cost-devvm-20261217`):
  without the flood three runs gave 0.93x / 1.15x, 0.95x / 1.03x and 0.92x / 1.00x (one of three over the p99
  limit); under the flood 38,267 vs 56,030 ops/s (0.68x), p99 2.23 vs 0.54 ms (4.1x), worse than before because the
  larger strangers' pool now completes more of the flood's handshakes. OPEN LIMIT, UNPROVEN CAUSE: under a handshake
  flood the section 9 limits are not met on this VM. cody said yes on 2026-12-17 00:42 UTC to an R640 run with spare
  cores, limits and method frozen in `docs/r640/TB_S3_TLS_COST.md`; kTLS or a revised acceptance stay his call.
- R640 run 1 (`TB_S3_TLS_COST.md` at `b07fe21`, branch `r640-s3-tls-cost`): INCOMPLETE, never a verdict. The flood
  was not matched between modes (median in-window ClientHellos/s 2,635 plain+flood, 5,861 TLS+flood; TLS rep 0
  337/s). Root cause, reproduced on the dev VM: the flood closed with FIN, so against the plain server its sockets
  sat in TIME_WAIT on the flood's own source ports; past about half of them `bind()` took about 3 ms instead of
  10 us. The generator now closes with a reset and runs on a fixed 11,600/s schedule; card `TB_S3_TLS_COST_2.md`.
  For information only: medians would have given 0.986x / 1.016x (G1) and 0.947x / 1.016x (G2, unequal floods).
- R640 run 2 (`TB_S3_TLS_COST_2.md` at `75f2ef7`, approved by Codex and Duet, cody's yes 02:47 UTC; branch
  `r640-s3-tls-cost-2`, fb92b74): **G1 PASS, G2 PASS**, 28 of 28 reps, no INCOMPLETE reason. G1 TLS vs plain 0.987x
  throughput (36,883 vs 37,370 ops/s), 1.016x p99 (516 vs 508 us); G2 TLS+flood vs plain+flood 0.948x (35,159 vs
  37,072 ops/s), 1.016x p99 (524 vs 516 us); throughput CV under 0.7% in every mode. Every flood rep held 11,600
  connects/s and 5,800 ClientHellos/s in the window, 0 errors; connections the server let complete: about 11,580/s
  plain, 7,480/s TLS. A newly preregistered experiment (reset-closed fixed-rate flood; only the section 9 limits
  carried over), never pooled with run 1. G2 covers this 8-address flood's cost only, not admission or DoS
  resistance in general (the 64+ source limit above stands). The dev VM's flood numbers above stay as recorded.
- The process tests in TLS mode (13): `tests/tls_suite.sh` (ctest label `tls_suite`, CI job `tls`) starts every
  `snc_server`, `snc_witness`, `snc_ctl`, `net_bench` and `snc_load` a test runs with a certificate of its role and a
  name for every peer it dials, and makes the test's own sockets TLS (an operator, a member towards a witness).
  Where a dialer names a port before anything listens there, the harness cannot know the owner's name, so the pair
  fixture (`test_health.Pair`) and the control-plane tests name their nodes. Cases that check a plaintext-only rule
  skip in TLS mode and say so: plaintext refusals (`test_listen_exposure` l2, l4), KEEP on the admin port
  (`test_health_baseline` kept, emfile_idle), the half-read eviction count under 300 silent connections
  (`test_health` T11: they never finish a handshake, the acceptor's pool bounds them), and `test_fail_closed` size.
  Not covered: `test_lab_witness_guard` (`lab.py` starts processes through a shell) and the in-process C++ tests
  beyond their TLS variants.
- Found and fixed by the suite: a finished handshake waited for its acceptor's 5 ms poll tick (witness, admin, seed;
  node links and the client port on their next poll), so every one-shot TLS ask paid up to 5 ms more. `Acceptor::fd()`
  is now an eventfd the handshake thread rings when a handshake ends; every acceptor loop polls it. An idle witness
  ask went from 5.7 to 2.4 ms (plain 0.12 ms; `test_tls` checks the fd). `HEALTH`'s `cert_days` moved to the end of
  the line: inserted mid-line it broke the append-only key order `test_gauges_admin` checks.
- KNOWN LIMIT, slot-move copy speed in TLS mode. Each copy-ahead `STAGE` (4 objects in `test_s1` health) opens 8
  one-shot TLS connections in 4 sequential levels:
  - the driver to the destination;
  - the destination's `PLACEMENT SYNC` to a witness;
  - that witness's READ round to all three witnesses, itself included;
  - its PREPARE round to the same three.

  A one-shot ask costs about 1.1 ms of dialer CPU and 1.3 ms of server CPU. On the dev VM (4 vCPU) the SYNC is
  10.7 ms in TLS, 2.15 ms plain, and a STAGE is about 24 ms in TLS, 8 ms plain. `test_s1` health (10,000 objects)
  ends its copy ahead at 56.8-60.9 s of the driver's 60 s deadline on the dev VM, against 20.1 s plain. The test
  prints the time (`health:` line), and the CI `tls` job echoes it. The deadline and the linearizable read are
  unchanged; nothing is skipped. Addressed by kept connections on this path (next item).
- Kept connections on the slot-move path, TLS mode only
  ([KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md](KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md) rev 4, approved by cody
  2026-12-17; this changes K0's "keep off in TLS"). Kept: the driver's asks to nodes (`migrate::Driver`), the
  destination's `PLACEMENT SYNC MOVE` to each witness, and that marked SYNC's READ and PREPARE rounds between
  witnesses, the witness's own acceptor included. Every other ask, the whole HA path, and ACCEPT and COMMIT stay
  one-shot. Rules as built:
  - R1, R2: before each reuse and before dispatching each request read from a kept connection, both ends check
    every certificate of the verified peer chain (`tls::chain_valid`) and the age cap: one hour, and never past
    30 days before the chain's first expiry (`ha::keep_until`). They close with `peer chain invalid: ...` or
    `age cap`. A chain within the expiry warning is never kept.
  - R3: the dialer runs the same name and member check as a one-shot dial before `KEEP 1`.
  - R4, R5: any timeout or error closes the connection with RST; a lost reply counts as a missing reply, and
    `read_linear` is unchanged (a failed round retries on a higher ballot).
  - R6: at most 8 kept connections per peer address on the admin port and on the witness (`NO keep full`); a
    refused or failed KEEP falls back to one-shot asks and is retried after 60 s, as in K0. In TLS mode the KEEP
    dial is the request's own dial, so a request never has two dials open.
  - One deadline: a kept request, its KEEP dial and its one-shot fallback (`ha::ask_by`) all run against one
    absolute `ha::Deadline`. Every wait (connect, TLS handshake, send and TLS flush, reply) gets its time from
    `ha::left_ms`, an expired budget never reaches `poll`, a signal resumes a wait toward the same deadline, and a
    reply after it is not accepted.
  - Not changed, recorded as a limit: the one-shot `ha::ask` of every other caller, the HA path included, still
    gives connect, handshake and read each the full timeout, and `write_all` may wait 5 s per stalled write, so an
    unmarked Paxos round's 300 ms ask can take longer than 300 ms. Only the shared helpers' signal handling changed
    there (`wait_fd`, `read_line`, `tls::handshake`).
  - Tests: `test_tls_keep` (leaf, intermediate: expiry at both ends of one connection, age cap) and
    `test_kept_move.py` (mark, silent, local, quorum, rotation). Debug hook: `DEBUG STALL-PROMISE MS N` behind
    `snc_witness --debug 1`.
- Tests: `tests/test_port_auth_client.py` C1 (client and operator over TLS on both shards; no certificate,
  self-signed, other CA, other cluster, expired, two URIs, member, no ALPN, wrong ALPN and plain TCP get no byte;
  handshakes off the shard CPUs), C2 (`net_bench` over TLS verifies; without `--tls-dir` it fails), C3 (`net_bench`
  sends nothing to a server with an operator, client or other-cluster certificate), C4 (TLS pair with client ports:
  `net_bench --session` survives SIGKILL of the primary, verified, term 1), C5 (new clients under the 8-address
  flood); `test_tls_write` (a client keeps sending to a slow server that never answers). `test_port_auth` A5
  drops the `--port` refusal.

