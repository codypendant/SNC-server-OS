# tlsbench.py ROUNDS SECS DEPTH RATE ARM...: durable deposits, one node with 2 shards, OpenSSL client on every TLS arm
import subprocess,sys,os,re,time,tempfile,shutil,statistics as st
R='/tmp/rb/'; CA=R+'hsca'
ARGV=sys.argv[:]; sys.argv=['x',R+'bsx']; sys.path.insert(0,R+'wr/tests')
import test_port_auth as pa, test_listen_exposure as lx, witness_state
sys.argv=ARGV
arms={'plain':('bsx',0),'openssl':('bsx',1),'ring':('bring',1),'aws':('baws',1)}
rounds,secs,depth,rate=int(sys.argv[1]),sys.argv[2],sys.argv[3],sys.argv[4]; names=sys.argv[5:]
for n in ('n1','app'):
    if not os.path.isdir(f'{CA}/{n}'): subprocess.run(['bash',R+'wr/tools/snc_certs.sh','issue',CA,'member' if n=='n1' else 'client',n],check=True,stdout=subprocess.DEVNULL)
res={a:[] for a in names}
def run(a):
    b,tls=arms[a]; w=tempfile.mkdtemp(prefix='tlsb-',dir=R)
    t=lambda d:['--tls-dir',f'{CA}/{d}','--cluster-name','lab'] if tls else []
    if tls:
        pr=lx.Procs(w); ca=pa.CA.__new__(pa.CA); ca.dir=CA; ca.cluster='lab'; (wp,)=lx.free_ports(1)
        for n,r in (('w1','member'),('op','operator')):
            if not os.path.isdir(f'{CA}/{n}'): ca.issue(r,n)
        peers=pa.witnesses(pr,w,ca,['w1'],[wp]); la=['--leases',peers,'--lease-authority',pa.authority(peers,CA+'/op')]; stop=pr.stop
    else:
        au=witness_state.Authority(R+'bsx',w); la=au.args; stop=au.stop
    s=subprocess.Popen([f'{R}{b}/snc_server','--shards','2','--cpus','0,1','--port','23450','--data-dir',w+'/d','--objects','50000','--checkpoint-s','1000',*t('n1'),*la],stdout=open(w+'/log','w'),stderr=subprocess.STDOUT)
    try:
        for _ in range(100):
            time.sleep(.1)
            if 'space uuid' in open(w+'/log').read(): break
        o=subprocess.run([R+'bsx/net_bench','--port','23450','--threads','1','--cpus','2','--objects','20000','--seconds',secs,'--depth',depth,'--reads','0',*(['--rate',rate] if rate!='0' else []),*t('app')],capture_output=True,text=True,timeout=60)
        m=re.search(r'total ops/s (\d+)',o.stdout); l=re.search(r'deposit latency ns.*?p50 (\d+).*?p99 (\d+)',o.stdout)
        if not m: print(a,o.stdout[-500:],o.stderr[-500:],open(w+'/log').read()[-500:]); sys.exit(1)
        cpu=sum(map(int,open(f'/proc/{s.pid}/stat').read().rsplit(')',1)[1].split()[11:13]))
        return int(m[1]),int(l[1])/1e3,int(l[2])/1e3
    finally: s.kill(); s.wait(); stop(); shutil.rmtree(w)
for i in range(rounds):
    k=i%len(names)
    for a in names[k:]+names[:k]:
        res[a].append(run(a)); print(a,res[a][-1],flush=True)
base=[st.median(x) for x in zip(*res[names[0]])]
for a in names:
    m=[st.median(x) for x in zip(*res[a])]
    print(f'{a:8} ops/s {m[0]:9.0f} ({m[0]/base[0]:.3f})  p50 {m[1]:7.0f} us  p99 {m[2]:7.0f} us ({m[2]/base[2]:.3f})  ops {[x[0] for x in res[a]]} p99 {[round(x[2]) for x in res[a]]}',flush=True)
