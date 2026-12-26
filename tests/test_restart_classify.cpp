// Y1's classification of a restarted primary's probe answers
// (tools/restart_classify.h; docs/AFR_RESTART_YIELD_BUILD_PLAN.md S3, T27c, T28).
#include <cstdio>
#include <cstdlib>
#include <vector>

#include "../tools/restart_classify.h"

using namespace snc;
using Probe = Engine::Config::RestartShard;
using V = RestartVerdict;

static int fails = 0;
static void check(bool ok, const char* what) {
  if (!ok) {
    std::fprintf(stderr, "FAIL %s\n", what);
    ++fails;
  }
}

static Probe answered(u64 next, u64 sb_next, u32 sb_crc, bool lk = false, u32 lcrc = 0, u32 status = 0) {
  Probe r;
  r.next_lsn = next;
  r.answered = true;
  r.status = status;
  r.standby_next = sb_next;
  r.standby_crc = sb_crc;
  r.local_known = lk;
  r.local_crc = lcrc;
  return r;
}

int main() {
  const Probe gone;  // unanswered
  const Probe empty = answered(1, 1, 0);
  const Probe equal = answered(10, 10, 7, true, 7);
  const Probe behind = answered(10, 6, 9, true, 9);
  const Probe ahead = answered(9, 10, 5);
  const Probe unknown = answered(10, 10, 0, true, 7);
  const Probe differs = answered(10, 10, 8, true, 7);
  const Probe missing = answered(10, 10, 7, false);
  const Probe refused = answered(10, 10, 7, true, 7, 3);

  // T28: an empty standby stream, a known matching tail, a behind one: serve.
  check(classify_restart({empty, equal, behind}, false, true).kind == V::SERVE, "empty, equal, behind serve");
  // T28: a nonempty stream whose crc is unknown is a conflict, never a match.
  check(classify_restart({unknown}, false, true).kind == V::CONFLICT, "unknown crc is a conflict");
  check(classify_restart({unknown}, true, true).kind == V::CONFLICT, "unknown crc held under resume");
  check(classify_restart({differs}, false, true).kind == V::CONFLICT, "differing crc is a conflict");
  check(classify_restart({missing}, false, true).kind == V::CONFLICT, "local record missing is a conflict");
  check(classify_restart({refused}, false, true).kind == V::CONFLICT, "standby refusal is a conflict");
  check(classify_restart({ahead, equal}, false, true).kind == V::AHEAD, "ahead yields");
  // T27c: ahead on one shard, unanswered on another: resume never overrides.
  check(classify_restart({ahead, gone}, false, true).kind == V::AHEAD, "ahead + unanswered yields");
  check(classify_restart({gone, ahead}, true, true).kind == V::AHEAD, "ahead + unanswered refuses resume");
  // A conflict anywhere wins over ahead and unanswered.
  check(classify_restart({ahead, differs, gone}, true, true).kind == V::CONFLICT, "conflict wins");
  // Unanswered: never serves without the override; with it, serves.
  check(classify_restart({equal, gone}, false, true).kind == V::UNANSWERED, "unanswered refuses");
  const V r = classify_restart({equal, gone}, true, true);
  check(r.kind == V::SERVE && r.unanswered == 1, "resume serves, one unanswered");
  // An unlearned record (no group the witnesses served): unanswered serves,
  // an ahead or conflicting standby still refuses.
  check(classify_restart({gone, gone}, false, false).kind == V::SERVE, "unlearned, unanswered serves");
  check(classify_restart({gone, ahead}, false, false).kind == V::AHEAD, "unlearned, ahead yields");
  check(classify_restart({differs}, false, false).kind == V::CONFLICT, "unlearned, conflict holds");
  if (fails) return 1;
  std::printf("test_restart_classify: ok\n");
  return 0;
}
