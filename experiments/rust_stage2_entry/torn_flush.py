#!/usr/bin/env python3
"""A C++ flush of more than 2 MiB, cut short by a crash: do both engines read the same log?

Usage: torn_flush.py BIG_FLUSH NAME=READER... (a READER takes directories on stdin, as `big_flush read` does)
Runs twice; the second time every payload holds bytes that are a valid log record, as a client may send.

A crash may leave any part of the flush that was being written. Everything before it was synced. Each image keeps the
first, acknowledged flush and a part of the second; `lost` images also damage the first, which must be refused while a
frame of the second is left.
"""
import collections
import os
import random
import shutil
import subprocess
import sys
import tempfile

BLOCK = 4096
FIRST, SECOND = 20, 20000  # records of the two flushes
big, readers = sys.argv[1], dict(a.split("=", 1) for a in sys.argv[2:])


def images(size, start):
    """(kind, blocks of the second flush that are not written, blocks of the first that are lost)"""
    rng = random.Random(1)
    blocks = range(start, size)
    n = len(blocks)
    yield "whole", [], []
    yield "none of it", blocks, []
    for at in rng.sample(range(n), 60):
        yield "one block missing", [blocks[at]], []
        yield "cut off", blocks[at:], []
        yield "only the end", blocks[:at], []
    for _ in range(60):
        keep = rng.random()
        yield "random blocks", [b for b in blocks if rng.random() > keep], []
    for _ in range(30):
        keep = rng.random()
        yield "lost: first flush damaged", [b for b in blocks if rng.random() > keep], [1]
    for _ in range(30):
        keep = rng.random()
        ends = {blocks[0], blocks[-1]}
        yield "lost: and no later frame", [b for b in blocks if b in ends or rng.random() > keep], [1]


def main():
    for write in ("write", "write-forged"):
        run(write)


def run(write):
    work = tempfile.mkdtemp(prefix="snc-torn-")
    try:
        base = f"{work}/base"
        subprocess.run([big, write, base, str(FIRST), str(SECOND)], check=True, capture_output=True)
        wal = "wal/s000/0000000000000001.wal"
        with open(f"{base}/{wal}", "rb") as f:
            whole = f.read()
        used = len(whole.rstrip(b"\0"))
        size = -(-used // BLOCK)
        start = 1 + -(-(2 * 72 + FIRST * ((len_record(whole)))) // BLOCK)
        print(f"{write}, second flush: {size - start} blocks, {(size - start) * BLOCK / 2**20:.2f} MiB")
        table = collections.defaultdict(collections.Counter)
        differ = collections.Counter()
        d = f"{work}/image"
        shutil.copytree(base, d)
        for kind, missing, lost in images(size, start):
            image = bytearray(whole)
            for b in [*missing, *lost]:
                image[b * BLOCK:(b + 1) * BLOCK] = bytes(BLOCK)
            with open(f"{d}/{wal}", "r+b") as f:
                f.write(image)
            said = {}
            for name, reader in readers.items():
                r = subprocess.run(reader.split(), input=d + "\n", capture_output=True, text=True, check=True).stdout
                said[name] = r.strip()
                if r.startswith("ok"):
                    assert int(r.split()[1]) >= (0 if lost else FIRST), (kind, name, r)
                table[kind][name, r.split()[0]] += 1
            first = said[next(iter(readers))].split()
            for name, r in said.items():
                word, *numbers = r.split()
                log = word != first[0] or word == "ok" and numbers[:3] != first[1:4]
                differ[name, "log"] += log
                differ[name, "count of torn tails only"] += not log and word == "ok" and numbers[3] != first[4]
        for kind, counts in table.items():
            print(f"{kind:28}", *(f"{n}: {v} {c}" for (n, v), c in sorted(counts.items())), sep="  ")
        print("different from", next(iter(readers)))
        for (name, what), n in differ.items():
            print(f"  {name}, {what}: {n}")
    finally:
        shutil.rmtree(work)


def len_record(log):
    at = BLOCK + 72  # behind the segment header and the first frame
    return int.from_bytes(log[at + 4:at + 8], "little")


if __name__ == "__main__":
    os.environ.setdefault("LC_ALL", "C")
    main()
