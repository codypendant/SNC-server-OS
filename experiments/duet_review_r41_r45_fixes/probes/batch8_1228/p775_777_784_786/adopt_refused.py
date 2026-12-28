"""Duet: refused --io-fence-adopt on identical Rust-written directories: is io_fence left, and what does the next start without the flag do?
usage: adopt_refused.py BUILD RS WORK"""
import os, sys, shutil, importlib.util
spec = importlib.util.spec_from_file_location("pd", "/tmp/duet775b/scripts/probe_dirs.py")
pd = importlib.util.module_from_spec(spec); spec.loader.exec_module(pd)
try:
    rbase = pd.base_dir(pd.RS, "base_rs")
    def segs(d): return sorted(n for n in os.listdir(f"{d}/wal/s000") if n.endswith(".wal"))
    damages = {
        "role-standby": (lambda d: open(f"{d}/role", "wb").write(b"standby\n"), lambda d: open(f"{d}/role", "wb").write(b"primary\n")),
        "role-missing": (lambda d: os.unlink(f"{d}/role"), lambda d: open(f"{d}/role", "wb").write(b"primary\n")),
    }
    for name, (hurt, heal) in damages.items():
        for eng, binary in (("cxx", pd.CXX), ("rs", pd.RS)):
            d = f"{pd.WORK}/ar_{eng}"; shutil.rmtree(d, ignore_errors=True); shutil.copytree(rbase, d)
            os.unlink(f"{d}/io_fence"); hurt(d)
            c1, e1 = pd.run(binary, [*pd.ARGS, "--data-dir", d, "--io-fence-adopt"], d)
            fence_after = os.path.exists(f"{d}/io_fence")
            heal(d)
            c2, e2 = pd.run(binary, [*pd.ARGS, "--data-dir", d], d)
            last = lambda e: (e.strip().splitlines() or [""])[-1].replace(d, "D")[:120]
            print(f"{name:13} {eng:3} adopt-start: {c1} [{last(e1)}] io_fence written: {fence_after}; next start without flag after healing: {c2} [{last(e2)}]", flush=True)
            shutil.rmtree(d)
finally:
    pd.auth.stop()
