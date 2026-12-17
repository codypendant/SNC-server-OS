import ast,socket,threading,time,errno,ssl,struct,sys,subprocess,tempfile,os,resource
which,secs=sys.argv[1],float(sys.argv[2])
src=open(which+'.py').read();ns={'socket':socket,'threading':threading,'time':time,'errno':errno,'ssl':ssl,'struct':struct}
for n in ast.parse(src).body:
    if isinstance(n,ast.FunctionDef) and n.name in('hello','flood'): exec(compile(ast.Module([n],[]),'x','exec'),ns)
port=41000;data=tempfile.mkdtemp()
srv=subprocess.Popen(["/home/user/b357/snc_server","--shards","2","--cpus","0,1","--objects","200000","--data-dir",data,"--port",str(port)],stdout=open('/tmp/t3/srv.log','w'),stderr=subprocess.STDOUT)
time.sleep(2)
ports=[port,port+1]
stop=threading.Event();W=[]
for _ in range(2):
    n=dict.fromkeys(("attempts","errors","hellos","hello_errors","connected"),0)
    args=(ports,stop,n) if which=='old' else (ports,stop,n,5800)
    t=threading.Thread(target=ns['flood'],args=args);W.append((t,n));t.start()
prev=0;t0=time.time()
while time.time()-t0<secs:
    time.sleep(2);a=sum(n['attempts'] for _,n in W)
    tw=sum(1 for ln in open("/proc/net/tcp") if ln.split()[3]=="06")
    fds=len(os.listdir(f"/proc/{srv.pid}/fd"))
    print(f"{time.time()-t0:5.1f}s attempts/s {(a-prev)/2:7.0f} time_wait {tw} server_fds {fds}",flush=True);prev=a
stop.set();[t.join() for t,_ in W];srv.terminate();srv.wait()
print([dict(n) for _,n in W])
