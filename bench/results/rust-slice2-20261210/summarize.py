import csv,sys,statistics as st
rows=list(csv.reader(open(sys.argv[1])))
eng=[r for r in rows if r[0] in("engine","recovery","server","deep","tmpfs")]
seg=[r for r in rows if r[0]=="segment"]
med=lambda xs:st.median(float(x) for x in xs)
mm=lambda g,i:"%.0f (%.0f-%.0f)"%(med(r[i] for r in g),min(float(r[i]) for r in g),max(float(r[i]) for r in g))
groups={}
for r in eng: groups.setdefault((r[0],r[3],r[4],r[5],r[2]),[]).append(r)
order=["engine","deep","tmpfs","recovery","server"]
keys=sorted({k[:4] for k in groups},key=lambda k:(order.index(k[0]),int(k[1]),int(k[2]),int(k[3])))
print("%-8s %4s %5s %5s | %-24s | %-24s | %5s | %s"%("section","secs","depth","reads","rust ops/s","cxx ops/s","ratio","extra"))
for k in keys:
    R,C=groups[k+("rust",)],groups[k+("cxx",)]
    ratio=med(r[6] for r in R)/med(r[6] for r in C)
    extra="p50/p99 us rust %.0f/%.0f cxx %.0f/%.0f"%(med(r[7] for r in R)/1e3,med(r[8] for r in R)/1e3,med(r[7] for r in C)/1e3,med(r[8] for r in C)/1e3)
    if k[0] in("deep","tmpfs"):
        cpu=lambda g:med(float(r[12])/(float(r[6])*float(r[3]))*1e6 for r in g)
        extra+="; cpu us/op rust %.2f cxx %.2f"%(cpu(R),cpu(C))
    if k[0] in("engine","recovery") and len(R[0])>11 and R[0][11]:
        per=lambda g:med(float(r[10])/float(r[11])*1e6 for r in g)
        extra+="; recovery rust %.2fs/%.2fM rec (%.2f s/M) cxx %.2fs/%.2fM rec (%.2f s/M)"%(med(r[10] for r in R),med(r[11] for r in R)/1e6,per(R),med(r[10] for r in C),med(r[11] for r in C)/1e6,per(C))
    print("%-8s %4s %5s %5s | %-24s | %-24s | %5.2f | %s"%(k+(mm(R,6),mm(C,6),ratio,extra)))
g={}
for r in seg: g.setdefault((r[3],r[2]),[]).append(r)
print("commit mode | create ms | commits/s (min-max) | p50 us | p99 us | max us")
for k in sorted(g):
    G=g[k]; print(*k,"| %.1f | %s | %.0f | %.0f | %.0f"%(med(r[4] for r in G),mm(G,6),med(r[7] for r in G),med(r[8] for r in G),med(r[9] for r in G)))
