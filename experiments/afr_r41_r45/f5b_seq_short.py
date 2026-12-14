# AFR-R-44: kReqSequenced whose SeqPrefix is short, or names client_id 0.
import struct
from lib import *

d = work_dir("f5b")
port, adm = free_ports(2)
srv = server(d, "n", port, adm)
try:
    a = call(port, frame(CREATE, ACCOUNT, account(b"s")))["id"]
    for n in (0, 8, 15):
        r = call(port, frame(EXEC, GET_BALANCE, b"\x01" * n, target=a, flags=SEQ))
        print(f"GET_BALANCE, sequenced flag, {n} body bytes: status {r['status']}")
    dep = struct.pack("<qQ", 100, 1)
    for cid in (0, 77):
        b0 = balance(port, a)
        rs = [call(port, frame(EXEC, DEPOSIT, struct.pack("<QQ", cid, 1) + dep, target=a, flags=SEQ)) for _ in range(2)]
        print(f"sequenced deposit 100 sent twice, client_id {cid} seq 1: statuses {[r['status'] for r in rs]}, "
              f"replayed flag on 2nd {bool(rs[1]['flags'] & 4)}, balance {b0} -> {balance(port, a)}")
    r = call(port, frame(EXEC, DEPOSIT, dep, target=a, flags=SEQ))
    print(f"deposit, sequenced flag, 16 body bytes = its args alone (read as prefix client_id 100, seq 1, empty args): status {r['status']}, balance {balance(port, a)}")
finally:
    srv.stop()
    shutil.rmtree(d, ignore_errors=True)
