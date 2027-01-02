#!/bin/bash
# For trying power.py on one machine, as root: a "machine" is a disk of device-mapper on a file, with ext4. At a cut its
# writes fail from one moment to the next, and its server is killed: what was not on the disk yet is gone.
#   dm_machine.sh make|remove FILE     FILE.json is the machine for power.py; FILE.lies.json one whose disk loses what it
#                                      confirmed in the last second
#   dm_machine.sh cut|lie|up|sh FILE [COMMAND]
# SNC: a directory with snc_server, snc_witness, snc_ctl and snc_rs_*.
set -eu
what=$1 file=$(realpath -m "$2") name=snc-power
disk=/dev/mapper/$name at=$file.mnt

table() {  # the disk does something else from now on
  dmsetup suspend --noflush --nolockfs $name
  dmsetup load $name --table "$1"
  dmsetup resume $name
}

kill_server() {
  pkill -9 -f "data-dir $at/" || true
  while pgrep -f "data-dir $at/" > /dev/null; do sleep 0.05; done
}

case $what in
make)
  truncate -s 1G "$file"
  loop=$(losetup --show -f "$file")
  echo "$loop $(blockdev --getsz "$loop")" > "$file.loop"
  read -r loop size < "$file.loop"
  dmsetup create $name --table "0 $size linear $loop 0"
  mkfs.ext4 -q $disk
  mkdir -p "$at" && mount $disk "$at"
  echo 0 > "$file.count"
  for lies in "" .lies; do
    cat > "$file$lies.json" <<J
{"shell": ["$(realpath "$0")", "sh", "$file"], "link": null, "ports": {"client": 21000, "admin": 21010, "witness": 21020},
 "cut": "$(realpath "$0") ${lies:+lie $file && sleep 1 && $(realpath "$0") }cut $file", "up": "$(realpath "$0") up $file",
 "count": "cat $file.count", "dir": "$at/snc$lies", "programs": {"cxx": "$SNC", "rust": "$SNC"},
 "witness": {"cxx": "$SNC", "rust": "$SNC"}, "shards": 2, "workers": 6}
J
  done ;;
lie)
  read -r loop size < "$file.loop"
  table "0 $size flakey $loop 0 0 3600 1 drop_writes" ;;
cut)
  read -r loop size < "$file.loop"
  table "0 $size error"
  echo $(($(cat "$file.count") + 1)) > "$file.count"
  touch "$file.off"
  kill_server
  umount "$at"
  blockdev --flushbufs $disk || true ;;
up)
  read -r loop size < "$file.loop"
  table "0 $size linear $loop 0"
  mount $disk "$at"
  rm -f "$file.off" ;;
sh)
  [ ! -e "$file.off" ] && exec sh -c "$3" ;;
remove)
  kill_server
  umount "$at" 2>/dev/null || true
  dmsetup remove $name
  losetup -d "$(cut -d' ' -f1 "$file.loop")" ;;
esac
