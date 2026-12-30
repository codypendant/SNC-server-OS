"""AFR-R-15 on a real standby: a frame that claims 4 GiB is kept in memory for as long as bytes come.
Usage: standby_memory.py BUILD_DIR"""
import os
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time

BUILD = sys.argv[1]
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../tests"))
import test_fail_closed as fc  # noqa: E402
import witness_state  # noqa: E402

work = tempfile.mkdtemp(prefix="snc-s4-")
auth = witness_state.Authority(BUILD, work)
port = 23470
uuid = bytes(range(1, 17))
node = subprocess.Popen([f"{BUILD}/snc_server", "--shards", "1", "--port", "23460", "--standby", str(port), "--data-dir",
                         f"{work}/d", "--space-uuid", uuid.hex(), *auth.args],
                        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
try:
    rss = lambda: int(re.search(r"VmRSS:\s+(\d+)", open(f"/proc/{node.pid}/status").read())[1]) >> 10  # noqa: E731
    until = time.time() + 20
    while True:
        try:
            s = socket.create_connection(("127.0.0.1", port), 5)
            break
        except OSError:
            assert time.time() < until and node.poll() is None, node.stdout.read()
            time.sleep(0.1)
    authority = int(auth.args[auth.args.index("--lease-authority") + 1], 16)
    crc = 1 ^ 0xFFFFFFFF  # one shard owns all 4,096 slots; the CRC starts from the number of shards
    for _ in range(2 * 4096):
        crc = fc._CRC32C[crc & 0xFF] ^ crc >> 8
    slot_crc = crc ^ 0xFFFFFFFF
    s.sendall(struct.pack("<8s16sHHIQ16sQ", b"SNCREPL6", uuid, 0, 1, slot_crc, 0, os.urandom(16), authority))
    magic, status = struct.unpack("<8sI20x", s.recv(32, socket.MSG_WAITALL))
    assert (magic, status) == (b"SNCREPL6", 0), (magic, status)
    print("accepted, RSS", rss(), "MiB")
    s.settimeout(30)
    s.sendall(struct.pack("<IIQQ", 0xFFFFFFF0, 0, 1, 1))
    for sent in range(1, 1025):
        s.sendall(bytes(1 << 20))
        if sent % 256 == 0:
            time.sleep(0.3)
            print("sent", sent, "MiB of one frame, RSS", rss(), "MiB")
finally:
    node.kill()
    node.wait()
    auth.stop()
    shutil.rmtree(work)
