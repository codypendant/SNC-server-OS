#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iterator>
#include <string>
#include "harness.h"
#include "snc/snc.h"
#include "snc/storage.h"
using namespace snc;
static u64 g_next = kFirstBlockLease;
static bool auth(u64 want, u64& lo, u64& hi, u64& id){ id=0xb2; lo=g_next; hi=g_next+=65536; return want<=hi-lo; }
Engine::Config cfg(const std::string& d, bool init){ Engine::Config c; c.runtime.n_shards=1; c.runtime.pin=false; c.expected_objects=1024; c.data_dir=d; c.init=init; c.wal_segment_bytes=1u<<20; c.lease_blocks=auth; c.lease_authority=0xb2; return c;}
std::string slurp(const std::string& p){ std::ifstream f(p); return {std::istreambuf_iterator<char>(f),{}}; }
bool rec(const std::string& d){u64 id; return read_lease_authority(d,id)==AuthorityRead::OK;}
int main(){
  std::string d="/tmp/snc-misdirected"; std::system(("rm -rf "+d).c_str());
  { Engine e(cfg(d,true)); e.start(); e.stop(); }
  write_lease_authority(d, 0xb2);  // EMULATES the record a HelloAck would write (role primary)
  printf("before: role=%s record=%d\n", slurp(d+"/role").c_str(), rec(d));
  // one misdirected --standby start, with a wrong --lease-authority: fails at once
  try { Engine::Config c=cfg(d,true); c.standby=true; c.standby_host="127.0.0.1"; c.replica_port=29977; c.lease_authority=0xc3; Engine s(c); s.start(); s.stop(); puts("standby started?"); }
  catch(const std::exception& ex){ printf("standby start threw: %s\n", ex.what()); }
  printf("after: role=%s record=%d\n", slurp(d+"/role").c_str(), rec(d));
  try { Engine e(cfg(d,false)); e.start(); e.stop(); puts("primary restart: started"); }
  catch(const std::exception& ex){ printf("primary restart refused: %s\n", ex.what()); }
}
