# R640 card D02-SB-SPACING: is the superblock slot spacing qualified on the data disk?

**Time: about 10 minutes.** Read-only on the host's settings. No root. No load, no benchmark.

For Claude Code on the R640, in the lab's checkout of codypendant/SNC-server-OS. Run exactly these steps, in order,
and nothing else. Bash timeout 600000 ms for every block. If a step says stop, stop and report.

**Why.** AFR-D-02 slice 3 places the four superblock slots `M = 4 MiB + 8 KiB` apart (`kSbSpacing`,
`include/snc/storage.h`), so that one device command of up to 4 MiB, misdirected, can reach at most one slot. The
design (`docs/AFR_001_D02_CRASH_DESIGN.md` section 2, "As built") states two limits and calls the R640's PERC
unqualified until checked: (1) the block layer may send one command larger than 4 MiB if `max_sectors_kb` is above
4096; (2) file offsets do not promise device placement, so the slots must be checked where ext4 put them. This card
collects both facts. It changes no setting and runs no engine load.

**Criteria, fixed before results.** QUALIFIED only if all three hold; otherwise UNQUALIFIED, naming each failed item.
Missing data is UNQUALIFIED, not PASS.
- **Q1.** Every block device in the stack under `/srv/snc-data` has `max_sectors_kb` at most 4096.
- **Q2.** The disk the kernel sees is the SSD itself: its `model` in step 2 is the Samsung SSD (non-RAID
  passthrough). A PERC virtual disk is UNQUALIFIED on this card, even on one drive: this card has no read-only
  evidence that maps the virtual disk to its drives. That case needs its own card.
- **Q3.** In each of 5 fresh spaces, every slot (8 KiB at file offsets `0` and `M` of `superblock.a` and
  `superblock.b`) lies inside one physical extent, and every two of the four slots start at least `M` =
  4,202,496 bytes apart on the device.

**Writes.** Only `/srv/snc-data/d02-sb-spacing/`, which step 1 creates and which must not exist before; it is
deleted in step 5 only after the push succeeds. Results go to branch `r640-d02-sb-spacing`.

## 1. Identity and build (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; git checkout main && git pull --ff-only; git rev-parse HEAD; git status --short | head
T=/srv/snc-data/d02-sb-spacing; mkdir "$T" || { echo "STOP: scratch exists or unavailable"; ls -la "$T"; exit 1; }; echo "SCRATCH OK"; uname -r; findmnt /srv/snc-data; df -BG --output=avail /srv/snc-data
O=$HOME/openssl-3.5.10; test -f "$O/lib/libssl.a" && echo "OPENSSL OK $O"
cmake -S . -B "$T/build" -DCMAKE_BUILD_TYPE=RelWithDebInfo -DOPENSSL_ROOT_DIR="$O" > /dev/null && cmake --build "$T/build" -j 16 --target xengine > /dev/null && echo "BUILD OK"
grep -n "kLargestDeviceWrite = \|kSbSpacing = " include/snc/storage.h
```
Stop if `SCRATCH OK` is missing (the block stops before building; do not touch the directory, report its listing), `git status` lists anything, `/srv/snc-data` is not ext4, `OPENSSL OK` or `BUILD OK` is missing (do not build OpenSSL
here; report it), or the two constants are not
`4ull << 20` and `kSbSlot + kLargestDeviceWrite`.

## 2. The block stack (Claude Code)
```bash
T=/srv/snc-data/d02-sb-spacing; SRC=$(findmnt -n -o SOURCE /srv/snc-data); echo "source $SRC"
lsblk -s -o NAME,KNAME,TYPE,SIZE,MODEL,VENDOR,TRAN,ROTA,MIN-IO,OPT-IO,PHY-SEC,LOG-SEC "$SRC" | tee "$T/lsblk.txt"
for k in $(lsblk -s -n -o KNAME "$SRC"); do q=/sys/class/block/$k; [ -d "$q/queue" ] || q=$(dirname "$(readlink -f "$q")")
  echo "== $k ($q)"; for f in max_sectors_kb max_hw_sectors_kb optimal_io_size minimum_io_size logical_block_size physical_block_size write_cache rotational scheduler; do
    printf '%s %s\n' "$f" "$(cat "$q/queue/$f" 2>/dev/null)"; done
  for f in vendor model rev; do printf '%s %s\n' "$f" "$(cat "$q/device/$f" 2>/dev/null)"; done
done | tee "$T/queue.txt"
lspci -nn | grep -i -E "raid|sas|perc" | tee "$T/controller.txt"
```
Report the table and, for each device, `max_sectors_kb` and `model`. If `model` names a PERC virtual disk instead of
the Samsung SSD, Q2 is UNQUALIFIED (no mapping evidence); report it and go on. Do not install or run any RAID tool.

## 3. Slot placement in 5 fresh spaces (Claude Code)
```bash
T=/srv/snc-data/d02-sb-spacing; M=4202496; rm -f "$T/placement.txt"
for i in 1 2 3 4 5; do D="$T/space-$i"; "$T/build/xengine" write "$D" > /dev/null || { echo "WRITE FAILED $i"; break; }
  for f in a b; do echo "== space $i superblock.$f"; filefrag -v -b1 "$D/superblock.$f"; done
done >> "$T/placement.txt" 2>&1
python3 - "$T/placement.txt" "$M" <<'EOF'
import re, sys
text, M = open(sys.argv[1]).read(), int(sys.argv[2])
ok = True
spaces = {}
for m in re.finditer(r"(?m)^== space (\d+) superblock\.([ab])\n(.*?)(?=^== |\Z)", text, re.S):
    ext = [tuple(int(x) for x in e) for e in re.findall(r"^\s*\d+:\s+(\d+)\.\.\s*(\d+):\s+(\d+)\.\.\s*(\d+):", m.group(3), re.M)]
    for off in (0, M):
        hit = [e for e in ext if e[0] <= off and off + 8191 <= e[1]]
        if not hit:
            print(f"space {m.group(1)} {m.group(2)} slot @{off}: not inside one extent"); ok = False; continue
        lo, _, plo, _ = hit[0]
        spaces.setdefault(m.group(1), []).append((m.group(2), off, plo + off - lo))
for s, slots in sorted(spaces.items()):
    if len(slots) != 4: print(f"space {s}: {len(slots)} slots found"); ok = False; continue
    starts = sorted(p for _, _, p in slots)
    gap = min(b - a for a, b in zip(starts, starts[1:]))
    print(f"space {s}: device byte offsets {[(f, o, p) for f, o, p in slots]} min distance {gap}")
    ok &= gap >= M
print("Q3", "PASS" if ok and len(spaces) == 5 else "FAIL")
EOF
```
`filefrag -b1` prints extents in bytes, relative to the file system's device (the partition or LV in step 2). Report
the five `space` lines and the `Q3` line.

## 4. Verdict (Claude Code)
Apply Q1-Q3 above to steps 2 and 3, as written, and report QUALIFIED or UNQUALIFIED with the failed items. Do not
change `max_sectors_kb` or any controller setting to make a check pass.

## 5. Push the results and clean up (Claude Code)
```bash
cd "$(git rev-parse --show-toplevel)"; T=/srv/snc-data/d02-sb-spacing; R=bench/results/r640-d02-sb-spacing; mkdir -p "$R"
cp "$T"/lsblk.txt "$T"/queue.txt "$T"/controller.txt "$T"/placement.txt "$R"/
uname -r > "$R/kernel.txt"; git rev-parse HEAD > "$R/commit.txt"
git checkout -b r640-d02-sb-spacing && git add "$R" \
  && git -c user.name="R640 lab $(id -un)" -c user.email="$(id -un)@r640.invalid" \
    commit -q -m "R640 D02-SB-SPACING: block stack and superblock slot placement" \
  && git push -u origin r640-d02-sb-spacing && echo "PUSHED" && rm -rf "$T" && echo "CLEANED" && git checkout main
```
Report `PUSHED`, `CLEANED` and the verdict. If `PUSHED` is missing, `$T` and the local branch stay as they are:
report the error and stop.

## Amendment 1 (2026-12-24, owner decision D-P2)

`docs/handoff/D02_SB_Placement_Owner_Decision.md`. The criteria above are the card as run on 2026-12-23, and they
stay as written. For future runs, and for the re-judgement of the 2026-12-23 evidence, **Q3** reads:

- **Q3 (amended).** In each of 5 fresh spaces, every slot's 8 KiB maps to one contiguous device range, and the two
  copies of each generation start at least `M` = 4,202,496 bytes apart on the device. Those copies are `superblock.a`
  and `superblock.b` at file offset 0, and `superblock.a` and `superblock.b` at file offset `M`. The distance
  between slots of different generations is not judged (`docs/AFR_D02_SB_PLACEMENT_DESIGN.md` section 2).

Q1 and Q2 are unchanged.

**Steps 3 and 4 for future runs.** The checker in step 3 judges the original Q3 (all four starts, one extent per
slot), so on the 2026-12-23 evidence it still prints `Q3 FAIL`. Its `Q3` line is historical and is not a verdict in
a future run. In a future run, step 3 still collects `placement.txt` and prints its lines, and then this judges
amended Q3:
```bash
python3 bench/d02_sb_q3.py /srv/snc-data/d02-sb-spacing/placement.txt
```
It pairs `superblock.a` and `superblock.b` by file offset (0 and `M`). It requires each slot's 8 KiB to be fully
mapped, by extents that meet on the device, with no `unknown_loc`, `delalloc`, `encoded`, `not_aligned`, `inline` or
`shared` flag. It prints one line per space and `Q3 (amended) PASS` or `FAIL`. Step 4 applies Q1, Q2 and this amended
Q3, and reports its `Q3 (amended)` line. `tests/test_d02_sb_q3.py` checks it against the R640 shape and against
too-close, split, sparse and flagged slots. On the saved evidence (`r640-d02-sb-spacing` 32099df7) it prints
distances of 8,388,608 for every pair and `Q3 (amended) PASS`.
