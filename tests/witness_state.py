"""--new-state for test witnesses (docs/PAXOS_BALLOTS.md 6): snc_witness
starts only on an existing state file, or with --new-state 1 on its first
start. Test clusters start every witness fresh and restart it on the same
file, so the flag goes on when the file does not exist yet."""
import os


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
