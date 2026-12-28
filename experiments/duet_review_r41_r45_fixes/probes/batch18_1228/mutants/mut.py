# Applies mutant NAME to the Rust source under ROOT (argv[1]); exact text replace, fails if text not found once.
import sys
root, name = sys.argv[1], sys.argv[2]
M = {
 "A_refused_logged": ("src/shard.rs",
  "        if let Err(rej) = (op.validate)(&payload, args) {\n            return",
  "        if let Err(rej) = (op.validate)(&payload, args) {\n            let mut o = Object { type_id, schema_ver: t.schema_ver, version: 1, payload: payload.clone(), last_lsn: 0, deleted: false };\n            let _ = o.log(&mut self.wal, RecType::Create, id);\n            self.objects.insert(id, o);\n            return"),
 "B_refused_kept_unlogged": ("src/shard.rs",
  "        if let Err(rej) = (op.validate)(&payload, args) {\n            return",
  "        if let Err(rej) = (op.validate)(&payload, args) {\n            let o = Object { type_id, schema_ver: t.schema_ver, version: 1, payload: payload.clone(), last_lsn: 0, deleted: false };\n            self.objects.insert(id, o);\n            return"),
 "C_respond_gone_panics": ("src/conn.rs",
  "            self.answered(id);\n        }\n    }",
  "            self.answered(id);\n        } else { panic!(\"client gone\"); }\n    }"),
 "D_fixed_uuid": ("src/space.rs",
  "    fs::File::open(\"/dev/urandom\")?.read_exact(&mut u)?;\n    Ok(u)",
  "    fs::File::open(\"/dev/urandom\")?.read_exact(&mut u)?;\n    let _ = u; Ok([7u8; 16])"),
 "E1_all_first_cpu": ("src/bin/snc_rs_server.rs",
  "let listed = flags.cpus.get(usize::from(s) % flags.cpus.len().max(1));",
  "let listed = flags.cpus.first(); let _ = s;"),
 "E2_pin_by_index": ("src/bin/snc_rs_server.rs",
  "let listed = flags.cpus.get(usize::from(s) % flags.cpus.len().max(1));",
  "let listed: Option<&i64> = None;"),
 "E3_no_pin": ("src/bin/snc_rs_server.rs",
  "            let _ = pin_to_cpu(cpu);",
  "            let _ = cpu;"),
 "F_lease_1s": ("src/lease.rs",
  "let end = Instant::now() + Duration::from_secs(5);",
  "let end = Instant::now() + Duration::from_secs(1);"),
 "G_no_twice_assert": ("src/shard.rs",
  "assert!(self.objects.insert(id, o).is_none(), \"ObjectID minted twice: {id}\");",
  "self.objects.insert(id, o);"),
 "H_lease_end_55": ("src/lease.rs",
  "const LEASE_END: u64 = 1 << 56;",
  "const LEASE_END: u64 = 1 << 55;"),
}
f, old, new = M[name]
p = f"{root}/{f}"
s = open(p).read()
assert s.count(old) == 1, (name, s.count(old))
open(p, "w").write(s.replace(old, new))
print("applied", name)
