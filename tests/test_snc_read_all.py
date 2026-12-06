#!/usr/bin/env python3
"""bench/durability/snc.py read_all against a fake server: more than 1,000 chunks of reads that all answer (the B2
recovery judge reads every one of 1M accounts; 256,261 reads here) complete, and reads that stay overloaded still stop. Run from the
repository root."""
import socket
import struct
import sys
import threading

sys.path.insert(0, "bench/durability")
import snc  # noqa: E402


def fake(overloaded, once=0):
    """Answers every read OK, or OVERLOADED always, or OVERLOADED the first time for the first `once` ids."""
    srv = socket.create_server(("127.0.0.1", 0))
    seen = set()

    def serve():
        c, _ = srv.accept()
        buf = b""
        with c:
            while True:
                data = c.recv(1 << 16)
                if not data:
                    return
                buf += data
                out = []
                while len(buf) >= 48:
                    req, buf = buf[:48], buf[48:]
                    key = req[24:40]
                    st = snc.OVERLOADED if overloaded or (int.from_bytes(req[32:40], "little") < once
                                                          and key not in seen) else snc.OK
                    seen.add(key)
                    out.append(struct.pack("<IHHQQ", 56, 0, st, 0, struct.unpack_from("<Q", req, 16)[0])
                               + b"\0" * 24 + struct.pack("<q", 7))
                try:
                    c.sendall(b"".join(out))
                except OSError:
                    return
    threading.Thread(target=serve, daemon=True).start()
    return srv.getsockname()[1]


def main():
    ids = [f"{i:032x}" for i in range(256 * 1001 + 5)]
    got = snc.read_all(fake(False), ids)
    ok = len(got) == len(ids) and set(got.values()) == {7}
    print("ok  " if ok else "FAIL", f"{len(ids)} reads in {len(ids) // 256 + 1} chunks all answered")
    got = snc.read_all(fake(False, once=600), ids)
    retried = len(got) == len(ids) and set(got.values()) == {7}
    print("ok  " if retried else "FAIL", "the same reads with 600 overloaded once are resent and all answered")
    ok &= retried
    try:
        snc.read_all(fake(True), ids[:1])
        stuck = False
    except RuntimeError as e:
        stuck = str(e) == "reads stay overloaded"
    print("ok  " if stuck else "FAIL", "a read that stays overloaded stops with 'reads stay overloaded'")
    return 0 if ok and stuck else 1


if __name__ == "__main__":
    sys.exit(main())
