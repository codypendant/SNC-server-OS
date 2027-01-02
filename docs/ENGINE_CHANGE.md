# Changing a cluster to the Rust programs, and back

Status: **PROPOSED**, part of gate 7 of [RUST_DEFAULT_PLAN.md](RUST_DEFAULT_PLAN.md). `tests/switch/papers.py` follows it
word for word: it takes the commands out of this page and runs them.

`snc_server`, `snc_witness` and `snc_ctl` exist twice, in C++ and in Rust. Both take the same options, speak the same
protocols and read and write the same files. So a process changes its engine like this: it stops, and the other program
starts with the same options on the same directory. One process at a time; the others may be of either engine meanwhile,
for as long as you like.

## Before the first change

1. **Names.** Let the services start the programs from a directory of links, `$BIN` here. `$CXX` is the C++ build
   directory and `$RUST` is `rust/target/release`, or wherever you installed them. Until now `$BIN` points to C++:

   ```sh id=cxx
   for x in server witness ctl; do ln -sfn "$CXX/snc_$x" "$BIN/snc_$x"; done
   ```

2. **Options.** Two are not in Rust, and it refuses them by name with exit 3: `--pages` and `--admission legacy`. Take
   them out first, in C++, with a normal restart.
3. **The C++ build.** It must write the `io_fence` file, as every build since AFR-R-49 does. From an older one, or for
   any directory without that file: first change to a current C++ build and stop that cleanly.
4. **First starts.** A node whose very first start did not finish is finished by the engine that began it. Start it there
   until it serves, and only then change it.
5. **Links between groups.** In a cluster with more than one group, a C++ build without the correction of AFR-R-72 starts
   the number in `links_generation` again when `--rejoin` takes a new directory, and the other groups then refuse that
   node's links. Keep the number outside the data directory with `--links-generation-file FILE`, or use builds of both
   engines that have the correction.
6. **Copies.** Every group shows `achievable=ha` in the `STATUS` of its primary. Of a standalone node or a static pair,
   take a backup ([BACKUP_RESTORE.md](BACKUP_RESTORE.md)). A witness-HA group has no supported backup; its standby is the
   copy.

## Over to Rust

1. Point the names to the Rust programs. Nothing that runs is changed by that:

   ```sh id=rust
   for x in server witness ctl; do ln -sfn "$RUST/snc_rs_$x" "$BIN/snc_$x"; done
   ```

2. **The witnesses, one at a time.** Stop one with `SIGTERM`, start it again with its usual options (never with
   `--new-state`), and wait until it answers `HEALTH` before you take the next. A majority is there all the time.
3. **Each group, one after the other, the standby first.** Stop it with `SIGTERM`, start it with its usual options, and
   wait until the primary's `STATUS` says `achievable=ha`. Meanwhile the primary answers reads, and its writes wait.
4. **Then the primary**, in the same way. If it is back within `--failover-ms`, it goes on as the primary. If not, the
   standby is promoted, and the old primary comes back with `--rejoin` as its standby. Wait for `achievable=ha` of
   whoever serves, then take the next group.
5. A **standalone node** is stopped and started. It serves nothing in between.
6. **Look at it.** `snc_ctl` from `$BIN` is the Rust one now. It must print the map that was there before:

   ```sh id=map
   "$BIN/snc_ctl" $TLS --control "$CONTROL" get
   "$BIN/snc_ctl" $TLS --control "$CONTROL" lease-authority
   ```

   Every node answers `HEALTH`, and every primary says `achievable=ha`, or `local` if it stands alone.

Slots may move during all this, driven by either `snc_ctl`.

## Back to C++

The same steps, with the names pointed to C++ again (the first command of this page). It works at any time, also halfway,
and with everything that was written meanwhile: no format of the disk or the wire differs, and none changes until the
owner ends the way back. It holds for the C++ build that the result of the gates names, not for older ones.

## When something goes wrong on the way

- **A process dies during its change.** Start it again with either engine. A node that does not start says why with the
  exit codes of [REPLICATION.md](REPLICATION.md), "Restart yield"; they mean the same in both, and so do its runbook's steps.
- **A slot move is broken off.** Run the same `snc_ctl move` again, with either tool.
- **The Rust programs misbehave.** Go back as above, one process at a time. Keep the logs and, of the node that showed
  it, a copy of the stopped directory.
- **A backup** taken with one engine is restored with either.
