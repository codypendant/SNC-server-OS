import os, signal, socket, sys, time, subprocess, select
P = 38411
pid = int(subprocess.check_output(["pgrep", "-f", f"snc_witness --port {P}"]).split()[0])
HELLO = b"\x16\x03\x01\x02\x00\x01"
def dial(src):
    s = socket.socket(); s.bind((src, 0)); s.connect(("127.0.0.1", P)); s.send(HELLO); return s
op_src, order = sys.argv[1], sys.argv[2].split(",")
res = []
for run in range(5):
    os.kill(pid, signal.SIGSTOP)
    op = dial(op_src); polls = [dial(a) for a in order]
    os.kill(pid, signal.SIGCONT); time.sleep(0.15)
    socks = [op] + polls
    r, _, _ = select.select(socks, [], [], 0)
    res.append(["X" if s in r else "." for s in socks])
    for s in socks: s.close()
    time.sleep(1.5)
print(f"operator {op_src}, polls from {order}: closed within 0.15 s (op first):", ["".join(x) for x in res])
