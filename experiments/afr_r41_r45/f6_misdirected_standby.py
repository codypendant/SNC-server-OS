# AFR-R-45: a --standby start pointed at a primary's directory.
import os, time
from lib import *

d = work_dir("f6")
p_cli, s_cli, repl, p_adm, s_adm, lp, lp2, x_cli, x_repl, x_adm, p_repl = free_ports(11)
la, auth = authority(d, lp)
la2 = Proc(witness_state.lease_authority(BUILD, str(lp2), f"{d}/leases2.state"), f"{d}/la2.log")
other = witness_state.authority_id(BUILD, lp2)
common = ["--space-uuid", "f6" * 16, "--leases", f"127.0.0.1:{lp}"]


def facts(name):
    role = open(f"{d}/{name}/role").read().strip() if os.path.exists(f"{d}/{name}/role") else "missing"
    return f"role={role} lease_authority_record={os.path.exists(f'{d}/{name}/lease_authority')}"


def try_start(name, cli, adm, extra):
    p = Proc([f"{BUILD}/snc_server", "--port", str(cli), "--admin-port", str(adm), "--data-dir", f"{d}/{name}",
              "--shards", "1", "--objects", "20000", *map(str, extra)], f"{d}/{name}.try.log", adm, wait=False)
    end = time.time() + 15
    while time.time() < end and p.p.poll() is None and not admin(adm, "HEALTH", 1):
        time.sleep(0.05)
    if p.p.poll() is None:
        return p, "started"
    last = [l for l in open(p.log).read().splitlines() if l.strip()][-1:]
    return None, f"exit {p.p.returncode}: {last[0][:160] if last else ''}"


def linked_pair(tag):
    sb = server(d, f"s{tag}", s_cli, s_adm, ["--standby", repl, *common, "--lease-authority", auth])
    pr = server(d, f"p{tag}", p_cli, p_adm, ["--replica-of", f"127.0.0.1:{repl}", *common, "--lease-authority", auth])
    end = time.time() + 20
    while not os.path.exists(f"{d}/p{tag}/lease_authority") and time.time() < end:
        time.sleep(0.05)
    ids = [call(p_cli, frame(CREATE, ACCOUNT, account(b"f6")))["id"] for _ in range(5)]
    return sb, pr, ids


procs = [la, la2]
try:
    for case, auth_given in (("A wrong --lease-authority", other), ("B right --lease-authority", auth)):
        tag = case[0]
        sb, pr, ids = linked_pair(tag)
        procs += [sb, pr]
        pr.stop()
        print(f"[{case}] primary stopped: {facts('p' + tag)}")
        x, how = try_start(f"p{tag}", x_cli, x_adm, ["--standby", x_repl, *common, "--lease-authority", auth_given])
        print(f"  misdirected --standby start: {how}")
        if x:
            x.stop()
        print(f"  after it: {facts('p' + tag)}")
        y, how = try_start(f"p{tag}", p_cli, p_adm, ["--replica-of", f"127.0.0.1:{repl}", *common,
                                                      "--lease-authority", auth])
        print(f"  restart as primary: {how}")
        if y:
            procs.append(y)
            y.stop()
        if tag == "A":
            sb.stop()
            s2 = server(d, "sA", s_cli, s_adm, ["--replica-of", f"127.0.0.1:{p_repl}", *common, "--lease-authority", auth])
            procs.append(s2)
            print(f"  recovery: old standby restarted as primary, balances of the 5 acked objects "
                  f"{[balance(s_cli, i) for i in ids]}")
            p2 = server(d, "pA", p_cli, p_adm, ["--standby", p_repl, *common, "--lease-authority", auth])
            procs.append(p2)
            end = time.time() + 20
            while "live=1" not in (admin(s_adm, "STATUS") or "") and time.time() < end:
                time.sleep(0.1)
            print(f"  old primary's directory rejoined as its standby: {'live=1' in (admin(s_adm, 'STATUS') or '')}")
            s2.stop(); p2.stop()
        sb.stop()
    for case, extra in (("C lone primary with lease blocks", [*common, "--lease-authority", auth]),
                        ("D lone primary without lease blocks", ["--space-uuid", "f6" * 16])):
        tag = case[0]
        pr = server(d, f"p{tag}", p_cli, p_adm, extra)
        procs.append(pr)
        ids = [call(p_cli, frame(CREATE, ACCOUNT, account(b"f6")))["id"] for _ in range(5)]
        pr.stop()
        print(f"[{case}] primary stopped: {facts('p' + tag)}")
        wrong = ["--lease-authority", other] if tag == "C" else []
        x, how = try_start(f"p{tag}", x_cli, x_adm, ["--standby", x_repl, *extra, *wrong])
        print(f"  misdirected --standby start{' (wrong --lease-authority)' if wrong else ''}: {how}")
        if x:
            x.stop()
        print(f"  after it: {facts('p' + tag)}")
        y, how = try_start(f"p{tag}", p_cli, p_adm, extra)
        print(f"  restart as primary: {how}" + (f", balances {[balance(p_cli, i) for i in ids]}" if y else ""))
        if y:
            procs.append(y)
            y.stop()
finally:
    for p in procs:
        p.stop()
    shutil.rmtree(d, ignore_errors=True)
