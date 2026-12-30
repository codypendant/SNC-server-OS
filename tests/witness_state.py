"""--new-state for test witnesses (docs/PAXOS_BALLOTS.md 6): snc_witness
starts only on an existing state file, or with --new-state 1 on its first
start. Test clusters start every witness fresh and restart it on the same
file, so the flag goes on when the file does not exist yet."""
import os
import re

GRANTED = "witness: NOT READY recorded; writes wait for the standby"
# A NOTREADY whose reply was lost can be chosen after the one asked again: READY
# is refused then, and the primary records NOT READY once more.
_ONLY_GRANTS = re.compile(
    rf"({GRANTED}\n)+"
    r"(witness: READY after v=\d+ refused \(NO not ready since v=\d+\); NOT READY again first\n"
    rf"(witness: recorded NOT READY \(this primary (started|was promoted)\) at v=\d+\n|{GRANTED}\n)({GRANTED}\n)*)*")


def only_grants(said):
    """True if a primary's witness lines between two READYs name no reason
    for NOT READY but its standby's stall (a grant)."""
    return _ONLY_GRANTS.fullmatch("".join(l + "\n" for l in said)) is not None


def since_ready(node, v, timeout=30):
    """The node's witness lines between its READY before NOT READY v and its
    first READY after it; None if no such READY in time."""
    import time
    t_end = time.time() + timeout
    while time.time() < t_end:
        said = [l for l in list(node.lines) if l.startswith("witness: ")]
        syncs = [(i, int(m[1])) for i, l in enumerate(said) if (m := re.search(r"back in sync \(READY after v=(\d+)", l))]
        later = [i for i, after in syncs if after >= v]
        if later:
            prev = max((i for i, _ in syncs if i < later[0]), default=-1)
            return said[prev + 1:later[0]]
        time.sleep(0.05)
    return None


def first_start(args, binary_knows_it=True):
    """args with --new-state 1 added when its --state file does not exist
    (and the binary has the flag: older builds in mixed-version tests do
    not, and need no file)."""
    args = [str(a) for a in args]
    state = args[args.index("--state") + 1]
    if binary_knows_it and not os.path.exists(state):
        return args + ["--new-state", "1"]
    return args


def lease_authority(build, port, state):
    """A lone snc_witness serving only mint lease blocks (LEASES TAKE), for
    a replicated pair with no witness watching it: pass --leases
    127.0.0.1:PORT to both nodes (docs/AFR_LEASE_REUSE.md 7.4)."""
    return first_start([f"{build}/snc_witness", "--port", port, "--state", state, "--id", "0",
                        "--peers", f"127.0.0.1:{port}"])


def authority_id(build, port, timeout=20):
    """The authority's identity, for snc_server --lease-authority
    (docs/AFR_LEASE_REUSE.md 7.7): port is a lone witness's port or a
    HOST:PORT,... control list; waits for an answer."""
    import subprocess
    import time
    end = time.time() + timeout
    while True:
        r = subprocess.run([f"{build}/snc_ctl", "--control",
                            str(port) if ":" in str(port) else f"127.0.0.1:{port}", "lease-authority"],
                           capture_output=True, text=True)
        if r.returncode == 0:
            return r.stdout.strip()
        if time.time() > end:
            raise RuntimeError(f"no lease authority identity after {timeout} s: snc_ctl exit {r.returncode}, "
                               f"stdout {r.stdout.strip()!r}, stderr {r.stderr.strip()!r}")
        time.sleep(0.1)


def outside_server_ports():
    """A free port below 20000, for an authority beside harnesses that pick server ports at random in 20000-32000
    without checking (bench/b2_snc.py, bench/b2_recover.py)."""
    import random
    import socket
    for p in random.sample(range(10000, 20000), 200):
        try:
            with socket.socket() as s:
                s.bind(("0.0.0.0", p))
            return p
        except OSError:
            pass
    raise RuntimeError("no free port in 10000-20000")


class Authority:
    """A lone node's lease authority (docs/AFR_LEASE_BLOCKS_FIRST_START.md LB-3): one snc_witness in work,
    its identity asked once. `args` go on every snc_server start that mints; stop() before work is removed."""

    def __init__(self, build, work, port=None):
        import subprocess
        import ports
        self.port = port or ports.free_ports(1)[0]
        state = os.path.join(work, f"authority-{self.port}.state")
        self.log = open(state + ".log", "a")
        self.proc = subprocess.Popen(lease_authority(build, str(self.port), state), stdout=self.log,
                                     stderr=subprocess.STDOUT)
        try:
            self.args = ["--leases", f"127.0.0.1:{self.port}", "--lease-authority", authority_id(build, self.port)]
        except BaseException:
            self.stop()
            raise

    def stop(self):
        if self.proc.poll() is None:
            self.proc.terminate()
        self.proc.wait()
        self.log.close()
