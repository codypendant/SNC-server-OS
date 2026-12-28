# Duet probe helper: one account CREATE on 127.0.0.1:PORT (frame layout as rust/tests/server.rs); prints status and owner hint.
import socket, struct, sys
port = int(sys.argv[1]); LEN = int(sys.argv[2]) if len(sys.argv) > 2 else 184
args = bytearray(LEN)
args[0:8] = struct.pack("<q", 0); args[8:16] = struct.pack("<Q", 1); args[16] = 3; args[17] = 1
args[24:27] = b"a@b"; args[88:89] = b"n"
hdr = struct.pack("<IBBBBIIQ16sQ", 48 + LEN, 2, 0, 0, 0, 256, 0, 1, bytes(16), 0)
s = socket.create_connection(("127.0.0.1", port)); s.settimeout(10); s.sendall(hdr + bytes(args))
h = b""
while len(h) < 48: h += s.recv(48 - len(h))
print("create status", struct.unpack_from("<H", h, 6)[0])
