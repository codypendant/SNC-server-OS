// What a primary restarting under witnesses does with its standby's probe
// answers (Y1, docs/AFR_RESTART_YIELD_BUILD_PLAN.md S3).
#pragma once

#include <cstdio>
#include <string>
#include <vector>

#include "snc/snc.h"

namespace snc {

struct RestartVerdict {
  enum Kind { SERVE, CONFLICT, AHEAD, UNANSWERED } kind = SERVE;
  std::string why;          // the shard and records behind CONFLICT or AHEAD
  unsigned unanswered = 0;  // shards that did not answer
};

// A conflict on any shard wins, then an ahead one; unanswered shards block
// unless `resume` (--resume-single-copy) or the record is unlearned (a
// group the witnesses never served: nothing there to promote).
inline RestartVerdict classify_restart(const std::vector<Engine::Config::RestartShard>& seen, bool resume,
                                       bool learned) {
  RestartVerdict v;
  std::string conflict, ahead;
  for (std::size_t s = 0; s < seen.size(); ++s) {
    const Engine::Config::RestartShard& r = seen[s];
    const std::string at = "shard " + std::to_string(s) + " ";
    const std::string lsn = std::to_string(r.standby_next - 1);
    if (!r.answered) {
      ++v.unanswered;
    } else if (r.status != 0) {
      conflict = at + "standby refused this primary (status " + std::to_string(r.status) + ")";
    } else if (r.standby_next > r.next_lsn) {
      if (ahead.empty()) ahead = at + "at LSN " + std::to_string(r.next_lsn) + " (standby " + lsn + ")";
    } else if (r.standby_next > 1 && r.standby_crc == 0) {
      conflict = at + "standby's record " + lsn + " is unverified (unknown crc)";
    } else if (r.standby_next > 1 && (!r.local_known || r.local_crc != r.standby_crc)) {
      conflict = at + "record " + lsn + (r.local_known ? " differs from the standby's" : " is not here to compare");
    }
  }
  if (!conflict.empty()) {
    v.kind = RestartVerdict::CONFLICT;
    v.why = conflict;
  } else if (!ahead.empty()) {
    v.kind = RestartVerdict::AHEAD;
    v.why = ahead;
  } else if (v.unanswered > 0 && !resume && learned) {
    v.kind = RestartVerdict::UNANSWERED;
  }
  return v;
}

}  // namespace snc
