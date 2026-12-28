# applies the mutant to worker.rs in the worktree given as $1
f="$1/rust/src/bin/snc_rs_server/worker.rs"
python3 - "$f" <<'PY'
import sys
p=sys.argv[1]; s=open(p).read()
old="    fn run<A: AsRef<[u8]>>(&mut self, to: Asker, c: &Call<A>) -> Option<Vec<u8>> {\n"
assert old in s
s=s.replace(old, old+"        if self.id == 1 && c.opts.expected_version == 777_777 && std::env::var_os(\"DUET_PANIC\").is_some() {\n            panic!(\"duet probe panic on shard 1\");\n        }\n",1)
open(p,'w').write(s)
PY
