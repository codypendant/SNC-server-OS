# Line-for-line model of victim() and the known-pool part of Acceptor::add (src/net/tls.cpp 783-827 at 9c2ac5ba).
def victim(pool, new):
    def count(a): return (a == new) + sum(q[0] == a for q in pool)
    most = max(count(p[0]) for p in pool)
    first = None
    for i, (a, heard, tag) in enumerate(pool):
        if count(a) != most: continue
        if not heard: return i
        if first is None: first = i
    return first
def add(pool, addr, tag, heard=True, cap=4):
    ev = None
    if len(pool) >= cap:
        i = victim(pool, addr); ev = pool[i][2]; del pool[i]
    pool.append((addr, heard, tag)); return ev
# Deployment: node A's admin port. Witnesses W1..W3 on hosts H1..H3 (known: A dials them); W2 shares host H2 with node B.
# Operator runs snc_ctl on H2. During a promotion each witness polls; each poll is a new handshake.
pool = []
add(pool, "H2", "operator snc_ctl")          # operator's ask arrives first, ClientHello sent (heard)
for t, a in enumerate(["H1", "H3", "H2", "H1", "H3", "H2"]):
    ev = add(pool, a, f"W{a[1]} poll {t}")
    if ev: print(f"arrival W{a[1]} poll {t}: evicted {ev}")
