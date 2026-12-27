import random, re, subprocess, sys
root="/tmp/duet746/w752"
random.seed(int(sys.argv[1]))
files=subprocess.check_output(["git","-C",root,"ls-files","src/*.cpp","src/*.h"],text=True).split()
files=[f for f in files if "seastar" not in f]
sites=[]
for f in files:
    t=open(f"{root}/{f}").read()
    for m in re.finditer(r"Status::(E_[A-Z_]+)",t):
        line=t.count("\n",0,m.start())
        if "case Status" in t[t.rfind("\n",0,m.start()):m.start()]: continue
        sites.append((f,m.start(),m.end(),m[1]))
codes=["E_BAD_ARGS","E_NOT_FOUND","E_STALE","E_BUSY","E_TYPE_MISMATCH"]
det=0;n=0
for f,s,e,c in random.sample(sites,int(sys.argv[2])):
    t=open(f"{root}/{f}").read()
    new=random.choice([x for x in codes if x!=c])
    open(f"{root}/{f}","w").write(t[:s]+"Status::"+new+t[e:])
    rc=subprocess.run(["python3",f"{root}/rust/parity/extract.py"],capture_output=True).returncode
    open(f"{root}/{f}","w").write(t)
    n+=1;det+=rc!=0
    print(f"{f}:{t.count(chr(10),0,s)+1} {c}->{new} detected={rc!=0}")
print(f"{det}/{n} detected of {len(sites)} sites")
