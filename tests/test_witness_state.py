#!/usr/bin/env python3
"""witness_state.Authority whose identity lookup fails: its witness is stopped, not left running.

Usage: test_witness_state.py BUILD_DIR
"""
import shutil
import subprocess
import sys
import tempfile

import witness_state

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"


def main():
    work, started, popen = tempfile.mkdtemp(prefix="snc-wstate-"), [], subprocess.Popen

    def recording(*a, **k):
        started.append(popen(*a, **k))
        return started[-1]

    def fails(*_):
        raise RuntimeError("identity lookup failed")
    subprocess.Popen, witness_state.authority_id = recording, fails
    try:
        witness_state.Authority(BUILD, work)
        raise AssertionError("Authority returned without an identity")
    except RuntimeError as e:
        assert str(e) == "identity lookup failed", e
    finally:
        subprocess.Popen = popen
        shutil.rmtree(work, ignore_errors=True)
    assert len(started) == 1 and started[0].poll() is not None, "the authority's witness still runs"
    print("test_witness_state: ok (a failed identity lookup stops the witness)")


if __name__ == "__main__":
    main()
