#!/bin/bash
# Duet #794 at 3f784625: mutants in a clean copy (/tmp/duet794b/wtm); each: build, test_server_cli on Rust, cargo test.
cd /tmp/duet794b/wtm || exit 1
export CARGO_TARGET_DIR=/tmp/duet794b/targetm CARGO_BUILD_JOBS=2
run() {
  name=$1; shift
  git checkout -q -- rust
  python3 -I /tmp/duet794b/out/probes/mutate.py "$@" || { echo "$name | PATTERN FAIL"; return; }
  (cd rust && cargo build --release -q 2>&1 | grep -E "^error" | head -3)
  cli=$(timeout 900 python3 tests/run_on_engine.py /tmp/duet794b/build /tmp/duet794b/targetm/release/snc_rs_server test_server_cli.py 2>&1 | grep -E "^test_server_cli|AssertionError|assert " | head -3 | tr '\n' ' ' | cut -c1-400)
  ct=$(cd rust && timeout 900 cargo test --release -q -- --test-threads=2 2>&1 | grep -E "^test result: FAILED|panicked at|^    [a-z_:]+$" | head -4 | tr '\n' ' ' | cut -c1-300)
  echo "$name | cli: $cli | cargo test failures: ${ct:-none}"
}
run M5-placement-every-time rust/src/shard.rs 'if block.is_none() {' 'if true {'
run M8-die-errno rust/src/bin/snc_rs_server.rs 'eprintln!("{what}: {}", strerror(&e));' 'eprintln!("{what}: {}", errno(&e));'
run M9-health-term-0 rust/src/bin/snc_rs_server/admin.rs '"role=n term={} uuid={} epoch=1' '"role=n term=0{} uuid={} epoch=1' '            self.term,
            self.uuid,
            self.leases,' '            "",
            self.uuid,
            self.leases,'
run M10-status-term-0 rust/src/bin/snc_rs_server/admin.rs '            self.term,
            self.uuid,
            self.desks.len(),' '            0,
            self.uuid,
            self.desks.len(),'
run M11-no-streams-after-term rust/src/shard.rs '            wal::streams(dir)?;
            if sb.lease_hi == 0 &&' '            if sb.lease_hi == 0 &&'
run M12-no-streams-without-superblock rust/src/shard.rs '                wal::streams(dir)?; // says more exactly what is wrong' ''
run M13-fence-accepts-any-entry rust/src/node.rs 'if !is.is_file() {' 'if false {'
run M14-ports-after-directory rust/src/bin/snc_rs_server.rs MOVE_PORTS
run M15-n2-before-role rust/src/shard.rs MOVE_N2
run M16-fence-lists-one-level rust/src/node.rs '        for f in list(&s)? {' '        for f in list(&s)?.into_iter().filter(|_| false) {'
git checkout -q -- rust
echo MUTANTS-DONE
