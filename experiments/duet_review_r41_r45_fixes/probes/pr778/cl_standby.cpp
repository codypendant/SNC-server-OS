// net::Client with sessions, pointed at a real standby with --standby-reads: connect must fail (nothing sequenced sent).
#include <cstdio>
#include <cstdlib>
#include "snc/net.h"
int main(int argc, char** argv) {
  snc::net::Client c;
  c.enable_session(1000, 500);
  const bool ok = c.connect("127.0.0.1", static_cast<snc::u16>(std::atoi(argv[1])));
  std::printf("connect to %s: %s %s\n", argv[1], ok ? "ACCEPTED as primary" : "refused", ok ? "" : c.error().c_str());
  return ok ? 1 : 0;
}
