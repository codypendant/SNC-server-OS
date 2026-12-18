# AFR-R-45 remaining window: a --standby start of a lone primary's directory (lease blocks, right
# --lease-authority) that fails after the superblock commit. E: its replica port is taken.
import os, socket, time
from lib import *

d = work_dir("f6b")
p_cli, repl, p_adm, lp, x_cli, x_repl, x_adm = free_ports(7)
la, auth = authority(d, lp)
common = ["--space-uuid", "f6" * 16, "--leases", f"127.0.0.1:{lp}", "--lease-authority", auth]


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


procs = [la]
try:
    pr = server(d, "pE", p_cli, p_adm, common)
    procs.append(pr)
    ids = [call(p_cli, frame(CREATE, ACCOUNT, account(b"f6")))["id"] for _ in range(5)]
    pr.stop()
    print(f"[E lone primary, replica port taken] primary stopped: {facts('pE')}")
    blocker = socket.socket()
    blocker.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    blocker.bind(("127.0.0.1", x_repl))
    blocker.listen(1)
    x, how = try_start("pE", x_cli, x_adm, ["--standby", x_repl, *common])
    blocker.close()
    print(f"  misdirected --standby start: {how}")
    if x:
        x.stop()
    print(f"  after it: {facts('pE')}")
    y, how = try_start("pE", p_cli, p_adm, common)
    print(f"  restart as primary: {how}" + (f", balances {[balance(p_cli, i) for i in ids]}" if y else ""))
    if y:
        procs.append(y)
        y.stop()
finally:
    for p in procs:
        p.stop()
    shutil.rmtree(d, ignore_errors=True)
