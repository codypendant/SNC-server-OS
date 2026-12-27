#!/usr/bin/env python3
"""Same state-file bytes to the C++ and the Rust witness: does each start, and what does it then hold?
Usage: statefile_probe.py CXX_WITNESS RUST_WITNESS WORKDIR"""
import os, socket, subprocess, sys, time
cxx, rs, work = sys.argv[1:4]
os.makedirs(work, exist_ok=True)

GOOD = (b"chosen ha/0 3 body three\nopen ha/0 4\npromised ha/0 1234\naccepted ha/0 1200 4 next one\n"
        b"chosen placement 2 map two\nopen placement 3\npromised placement 0\naccepted placement 0 0 -\n")
LEGACY = b"chosen 3 old body\nopen 4\npromised 77\naccepted 70 4 acc\n"

def flip(b, i, bit):
    b = bytearray(b); b[i] ^= 1 << bit; return bytes(b)

cases = {
  "good": GOOD, "empty": b"", "newline_only": b"\n\n", "legacy": LEGACY,
  "zero_4096": b"\0" * 4096, "zero_tail": GOOD + b"\0" * 64,
  "truncated_mid_line_number": GOOD[:GOOD.index(b"1234") + 2],
  "truncated_after_key": GOOD[:GOOD.index(b"promised ha/0") + 9],
  "truncated_in_body": GOOD[:GOOD.index(b"next one") + 3],
  "truncated_line_boundary_missing_promised": GOOD[:GOOD.index(b"promised ha/0")],
  "torn_no_final_newline": GOOD[:-1],
  "older_copy": b"chosen ha/0 2 body two\nopen ha/0 3\npromised ha/0 99\naccepted ha/0 0 0 -\n",
  "mixed_named_unnamed": GOOD + b"open 9\n",
  "open_one_field": b"open\n", "promised_one_field": GOOD + b"promised\n",
  "open_four_fields": b"open ha/0 4 5\n",
  "neg_number": b"promised ha/0 -1\n", "plus_number": b"promised ha/0 +5\n",
  "hex_number": b"promised ha/0 0x10\n", "num_suffix": b"promised ha/0 5abc\n",
  "u64_max": b"promised ha/0 18446744073709551615\n", "u64_over": b"promised ha/0 18446744073709551616\n",
  "num_21_digits_leading_zero": b"promised ha/0 000000000000000000005\n",
  "num_20_digits_leading_zero": b"promised ha/0 00000000000000000005\n",
  "chosen_no_version": b"chosen ha/0\n", "chosen_version_no_body": b"chosen ha/0 5\n",
  "accepted_no_value": b"accepted ha/0 5\n", "accepted_bad_ballot": b"accepted ha/0 x 5 b\n",
  "accepted_value_suffix": b"accepted ha/0 5 6x b\n",
  "unknown_key": b"hello ha/0 5\n", "crlf": GOOD.replace(b"\n", b"\r\n"),
  "tab_sep": b"promised\tha/0\t7\n", "vtab_sep": b"promised\x0bha/0\x0b7\n", "ff_sep": b"promised\x0cha/0\x0c7\n",
  "nul_in_machine": b"promised ha\x00/0 7\n", "nul_in_body": b"chosen ha/0 3 a\x00b\n",
  "high_bytes_machine": b"promised \xff\xfe 7\n",
  "dup_lines_last_wins": b"promised ha/0 9\npromised ha/0 3\n",
  "legacy_with_tab": b"open\t4\n", "legacy_chosen_named_style": b"chosen ha/0 3 x\nopen 4\n",
  "only_chosen_unnamed_like": b"chosen 3 x\n",
  "leading_space": b" promised ha/0 7\n", "nbsp_sep": b"promised\xa0ha/0 7\n",
  "chosen_body_leading_tab": b"chosen ha/0 3 \tx\n",
  "dir_not_file": None,
  "open_below_chosen": b"chosen ha/0 5 x\nopen ha/0 2\npromised ha/0 10\naccepted ha/0 9 2 y\n",
  "accepted_version_not_open": b"chosen ha/0 3 x\nopen ha/0 4\npromised ha/0 10\naccepted ha/0 9 7 y\n",
  "accepted_ballot_above_promised": b"chosen ha/0 3 x\nopen ha/0 4\npromised ha/0 10\naccepted ha/0 2000 4 y\n",
  "open_zero": b"open ha/0 0\n",
  "machine_only_promised": b"promised zz 5000\n",
}
for i in range(0, len(GOOD), 13):
    for bit in (0, 5):
        cases[f"bitflip_{i}_{bit}"] = flip(GOOD, i, bit)

def free_port():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p

def ask(port, line):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=2) as s:
            s.sendall(line + b"\n"); data = b""
            while not data.endswith(b"\n"):
                d = s.recv(65536)
                if not d: break
                data += d
            return data.rstrip(b"\n")
    except OSError as e:
        return None

def run(binary, tag, name, content):
    path = os.path.join(work, f"{name}.{tag}")
    if content is None:
        os.makedirs(path, exist_ok=True)
    else:
        with open(path, "wb") as f: f.write(content)
    port = free_port()
    p = subprocess.Popen([binary, "--port", str(port), "--state", path], stdout=subprocess.DEVNULL,
                         stderr=subprocess.PIPE)
    end = time.time() + 5; up = False
    while time.time() < end:
        if p.poll() is not None: break
        if ask(port, b"READ ha/0") is not None: up = True; break
        time.sleep(0.02)
    if not up:
        rc = p.wait(timeout=5); err = p.stderr.read().decode(errors="replace").strip()
        msg = err.replace(path, "STATE").split(";")[0][-100:]
        return ("refused", rc, msg), None
    reads = tuple(ask(port, b"READ " + m) for m in (b"ha/0", b"placement", b"ha\x00/0"))
    # A PREPARE at ballot 1500 on ha/0's open instance shows promised/accepted.
    probe = ask(port, b"PREPARE ha/0 4 1500 3 body three")
    p.kill(); p.wait()
    after = open(path, "rb").read() if content is not None else None
    return ("started", reads, probe), after

diffs = 0
for name, content in cases.items():
    c, cf = run(cxx, "c", name, content)
    r, rf = run(rs, "r", name, content)
    same = c[:2] == r[:2] if c[0] == "refused" else c == r
    if cf is not None and rf is not None and cf != rf:
        same = False; fdiff = True
    else:
        fdiff = False
    diffs += not same
    print(("SAME " if same else "DIFF ") + name)
    print("   C++ :", c); print("   Rust:", r)
    if fdiff: print("   file C++:", cf[:300]); print("   file Rust:", rf[:300])
print(f"{len(cases)} cases, {diffs} differ")
