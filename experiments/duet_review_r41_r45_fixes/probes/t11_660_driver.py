import sys, importlib.util, os
sys.argv = ["x", "/home/user/b490"]
sys.path.insert(0, "/home/user/w490/tests")
spec = importlib.util.spec_from_file_location("r33", "/home/user/w490/tests/test_afr_r33.py")
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
mode = os.environ.get("MODE", "new")
if mode == "old":
    import struct
    def old(d):
        recs = m.records(d)
        i = max(k for k, r in enumerate(recs) if r[3] & m.GROUP_NEXT)
        seg, s2, _, _ = recs[i + 1]
        b = bytearray(open(seg, "rb").read())
        total, = struct.unpack_from("<I", b, s2 + 4)
        cut = s2 if s2 % 512 == 0 else (s2 // 512 + 1) * 512
        if cut >= s2 + total: cut = s2 + 8
        end = (s2 // 4096 + 1) * 4096
        b[cut:end] = bytes(end - cut)
        open(seg, "wb").write(bytes(b))
        return recs[i][2]
    m.tear_closing_record = old
for v in (False, True):
    try:
        m.t11(v); print(f"t11({v}) ok")
    except Exception as e:
        print(f"t11({v}) FAILED: {type(e).__name__}: {str(e)[:150]}")
