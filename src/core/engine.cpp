// Engine: wires the core into the runtime and owns the control-thread side
// of persistence: superblock, recovery and checkpoint orchestration (spec
// section 12, recovery steps 1 to 9).
#include <dirent.h>
#include <fcntl.h>
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sched.h>
#include <sys/file.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

#include <algorithm>
#include <chrono>
#include <cstdlib>
#include <cstdio>
#include <ctime>
#include <functional>
#include <latch>
#include <map>
#include <numeric>
#include <optional>
#include <mutex>
#include <stdexcept>
#include <thread>
#include <utility>

#include "links_generation.h"
#include "seed.h"
#include "session.h"
#include "shard.h"
#include "slot_state.h"
#include "snc/trace.h"

namespace snc {

namespace {

// S3 (docs/S3_WRITEBACK.md): the window's upper limit, well inside the
// runtime's 256-entry io_uring queue, which the WAL shares.
constexpr u32 kMaxCkptWriteWindow = 64;

// Tests only (Engine::debug_ckpt_hold_commit).
std::atomic<bool> g_debug_ckpt_hold_commit{false};
std::atomic<bool> g_debug_ckpt_commit_reached{false};
// Tests only (S4-T5; Engine::debug_ckpt_hold_superblock).
std::atomic<bool> g_debug_ckpt_hold_sb{false};
std::atomic<bool> g_debug_ckpt_sb_reached{false};

struct EngineHooks {
  Engine::Config* cfg;
  std::vector<Shard*>* shards;
  std::vector<ShardStats>* final_stats;
  const SlotMap* slots;
  u64 lease_base;
  const ClusterMap* cluster;
  const std::atomic<bool>* serving;
  std::atomic<bool>* fenced;
  std::atomic<bool>* replicating;
  std::atomic<u8>* phases;
  std::atomic<u64>* epoch_hint;
  ShardGauges* gauges;  // one per shard (S0, observability)
  SyncTokens* sync_tokens;  // the node's final-sync tokens (S4)
  FollowupBoard* intake;    // follow-up intake counters (D.1)
  std::unique_ptr<LinksGeneration>* links_gen;  // D.2: opened before any shard starts its links
};

void hook_init(void* user) {
  auto* h = static_cast<EngineHooks*>(user);
  u16 id = sri_shard_id();
  auto* s = new Shard(id, *h->slots, h->lease_base + id, h->cfg->expected_objects,
                      h->cfg->runtime.pages);
  s->set_mint_local(h->cfg->mint_local);
  s->set_batch_remote(h->cfg->batch_remote);
  // Recovering: no follow-ups run until every shard has finished (see
  // Engine::recover, step 7).
  s->pause_emits(h->cfg->hold_emits || !h->cfg->data_dir.empty());
  s->set_withdraw_flag(h->fenced);
  s->set_replicating_flag(h->replicating);
  s->set_phases(h->phases);
  s->set_epoch_hint(h->epoch_hint);
  s->set_gauges(&h->gauges[id]);
  s->set_admission(Shard::Admission{h->cfg->admission_legacy, h->cfg->waiter_budget_bytes,
                                    h->cfg->wal_buffer_budget_bytes, h->cfg->pending_budget});
  {
    const Engine::Config& c = *h->cfg;
    Shard::Pacing p;
    p.on = c.ckpt_pacing;
    p.batch = c.ckpt_walk_batch;
    p.cfg.walk_min_ns = c.ckpt_walk_min_ns;
    p.cfg.walk_max_ns = c.ckpt_walk_max_ns;
    p.cfg.walk_ceiling_ns = c.ckpt_walk_ceiling_ns;
    p.cfg.walk_step_ns = c.ckpt_walk_step_ns;
    p.cfg.update_ns = c.ckpt_pace_update_ns;
    p.cfg.wal_high_pct = c.ckpt_wal_high_pct;
    p.cfg.wal_low_pct = c.ckpt_wal_low_pct;
    p.cfg.backlog_high_pct = c.ckpt_backlog_high_pct;
    p.cfg.backlog_low_pct = c.ckpt_backlog_low_pct;
    p.cfg.target_ns = c.ckpt_target_ms * 1'000'000;
    p.cfg.max_age_ns = c.ckpt_max_age_ms * 1'000'000;
    p.cfg.warn_pct = c.ckpt_warn_pct;
    s->set_pacing(p);
    s->set_ckpt_io(Shard::CkptIo{c.ckpt_io_dsync, c.ckpt_write_window});
    s->set_sync_tokens(h->sync_tokens);
    Shard::Intake in;
    in.wal_gate = c.followup_wal_gate;
    in.wal_cap = c.followup_wal_cap_bytes;
    in.window = c.followup_window;
    in.exchange_gate = c.exchange_gate;
    in.exchange_budget = c.exchange_budget;
    in.owner_gate = c.owner_followup_gate;
    in.link_hold_max = c.link_hold_max;
    s->set_intake(in, h->intake);
    Shard::Xnode x;
    x.accounting = c.xnode_accounting;
    x.listen_host = c.listen_host;
    x.gen = h->links_gen;
    x.hb_ns = u64{c.xnode_hb_ms} * 1'000'000;
    x.dead_ns = u64{c.xnode_dead_ms} * 1'000'000;
    x.release_ns = u64{c.xnode_release_ms} * 1'000'000;
    x.block_ns = u64{c.xnode_block_ms} * 1'000'000;
    s->set_xnode(x);
  }
  if (!h->cluster->groups.empty()) s->set_cluster(h->cluster, h->cfg->group_id, h->cfg->member);
  set_current_shard(s);
  (*h->shards)[id] = s;
  // In memory there is nothing to recover: links open at once.
  if (h->cfg->data_dir.empty()) s->start_links();
}

void hook_message(void*, const Msg& m) { current_shard()->on_message(m); }

void hook_batch(void*, const Msg* const* msgs, u32 n) {
  ObjectID ids[64];
  u32 k = 0;
  for (u32 i = 0; i < n && k < 64; ++i) {
    MsgKind kind = msgs[i]->kind;
    if (kind == MsgKind::EXEC_REQ || kind == MsgKind::DELETE_REQ || kind == MsgKind::EMIT) {
      ids[k++] = msgs[i]->target;
    }
  }
  if (k) current_shard()->prefetch(ids, k);
}

bool hook_poll(void* user) {
  auto* h = static_cast<EngineHooks*>(user);
  bool busy = current_shard()->poll();
  if (h->cfg->app_poll && h->serving->load(std::memory_order_acquire)) {
    busy |= h->cfg->app_poll(h->cfg->app_user, sri_shard_id());
  }
  current_shard()->flush_batches();  // after the app issued this iteration's requests
  return busy;
}

bool hook_quiesced(void*) { return current_shard()->quiesced(); }

void hook_fini(void* user) {
  auto* h = static_cast<EngineHooks*>(user);
  u16 id = sri_shard_id();
  current_shard()->publish_gauges(sri_now_ns(), /*force=*/true);  // stopped: the final values
  (*h->final_stats)[id] = current_shard()->stats();
  (*h->shards)[id] = nullptr;
  delete current_shard();
  set_current_shard(nullptr);
}

double since(std::chrono::steady_clock::time_point t) {
  return std::chrono::duration<double>(std::chrono::steady_clock::now() - t).count();
}

// DIR/role (docs/MIGRATION_FAIL_CLOSED.md 4.3, review of PR #39 item 4):
// whether this data directory holds a primary's own disk or a standby's
// replica prefix, which may be lossy. Correctness metadata: written whole,
// synced, renamed into place, the directory synced. Anything but exactly
// "primary" or "standby" reads as MALFORMED. A directory from before role
// files existed (superblock without kSbRoleTracked) lacks it, and its role
// is unknown: it starts as a standby, or as a primary only when adopted
// as one (docs/LEGACY_ROLE.md).
enum class DirRole { MISSING, PRIMARY, STANDBY, MALFORMED };

const char* role_name(DirRole r) {
  switch (r) {
    case DirRole::MISSING: return "missing";
    case DirRole::PRIMARY: return "primary";
    case DirRole::STANDBY: return "standby";
    case DirRole::MALFORMED: return "malformed";
  }
  return "?";
}

DirRole read_role(const std::string& dir) {
  const std::string path = dir + "/role";
  const int fd = ::open(path.c_str(), O_RDONLY | O_CLOEXEC);
  if (fd < 0) return errno == ENOENT ? DirRole::MISSING : DirRole::MALFORMED;
  char b[32];
  const ssize_t n = ::read(fd, b, sizeof(b));
  ::close(fd);
  const std::string s(b, n > 0 ? static_cast<std::size_t>(n) : 0);
  if (s == "primary\n") return DirRole::PRIMARY;
  if (s == "standby\n") return DirRole::STANDBY;
  return DirRole::MALFORMED;
}

void write_role(const std::string& dir, DirRole role) {
  const std::string path = dir + "/role", tmp = path + ".tmp";
  const std::string text = std::string(role_name(role)) + "\n";
  const int fd = ::open(tmp.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
  if (fd < 0 || ::write(fd, text.data(), text.size()) != static_cast<ssize_t>(text.size()) || ::fsync(fd) != 0) {
    if (fd >= 0) ::close(fd);
    storage_fatal("cannot write " + tmp);
  }
  ::close(fd);
  if (::rename(tmp.c_str(), path.c_str()) != 0) storage_fatal("cannot rename " + tmp);
  fsync_dir(dir);
}

// nullopt: an empty standby directory, which adopts its primary's history.
std::optional<History> open_history(const std::string& dir, HistoryRead got, History h, bool standby, bool fresh,
                                    bool remapped, const std::vector<u64>& top_hole,
                                    const std::vector<u64>& next_lsn, bool& dropped) {
  dropped = false;
  if (got != HistoryRead::OK && standby && !remapped) return std::nullopt;
  // A stream removed by a shard-count change starts again at LSN 1.
  bool restarted = false;
  for (std::size_t s = 0; s < h.forked_through.size(); ++s) {
    const u64 next = s < next_lsn.size() ? next_lsn[s] : 1;
    if (h.forked_through[s] != 0 && h.forked_through[s] >= next) {
      h.forked_through[s] = 0;
      restarted = true;
    }
  }
  std::size_t at = 0;
  for (std::size_t s = 0; s < top_hole.size(); ++s) {
    const u64 covered = s < h.forked_through.size() ? h.forked_through[s] : 0;
    if (top_hole[s] > covered) {
      dropped = true;
      at = s;
    }
  }
  if (got == HistoryRead::OK && !dropped && !remapped) {
    if (restarted) write_history(dir, h);
    return h;
  }
  if (h.forked_through.size() < top_hole.size()) h.forked_through.resize(top_hole.size(), 0);
  for (std::size_t s = 0; s < top_hole.size(); ++s) h.forked_through[s] = std::max(h.forked_through[s], top_hole[s]);
  h.id = random_uuid();
  write_history(dir, h);
  if (dropped) {
    std::fprintf(stderr,
                 "snc: recovery dropped an incomplete atomic group (stream %u, LSN %llu): new history; %s "
                 "(AFR-R-33)\n",
                 static_cast<unsigned>(at), (unsigned long long)top_hole[at],
                 standby ? "this standby must be reseeded" : "its standbys must be reseeded");
  } else if (remapped) {
    std::fprintf(stderr, "snc: the shard count changed: new history; %s must be reseeded\n",
                 standby ? "this standby" : "its standbys");
  } else if (!fresh) {
    std::fprintf(stderr, "snc: %s history file: new history; its standbys must be reseeded (AFR-R-33)\n",
                 got == HistoryRead::MISSING ? "no" : "a damaged");
  }
  return h;
}

void remove_tree(const std::string& path) {
  // Only used on flat directories this engine created (checkpoints).
  if (DIR* d = ::opendir(path.c_str())) {
    while (dirent* e = ::readdir(d)) {
      std::string n = e->d_name;
      if (n != "." && n != "..") ::unlink((path + "/" + n).c_str());
    }
    ::closedir(d);
  }
  ::rmdir(path.c_str());
}

const char* const kNoRebindRecord = "--rebind-authority: this directory records no lease authority to rebind";

// AD-1: a directory that ever minted from its own counter never takes a
// block, in any role. Its IDs may repeat another directory's.
void refuse_counter_history(const Superblock& sb) {
  if (sb.lease_hi == 0 && sb.next_lease > 1 && sb.next_lease <= kFirstBlockLease) {
    throw std::runtime_error(
        "this data directory minted IDs from its own counter (no lease blocks), so it never joins a lease "
        "authority, a replicated pair or a cluster (AD-1): start a new directory with lease blocks");
  }
}

void refuse_one_copy(const std::string& dir, bool both) {
  if (!both) {
    throw std::runtime_error("a superblock copy in " + dir + " is missing or damaged, and a first lease block needs "
                             "both (AD-2): if it is a standby whose role file reads \"standby\", restart it once as one to "
                             "rewrite it; otherwise reseed it");
  }
}

// N2 (docs/AFR_SPACE_LINEAGE.md section 4): a directory with no lease
// authority on record takes its first one only if it never held a block.
void refuse_held_block(const std::string& dir, const Superblock& sb) {
  const bool held = sb.lease_hi != 0 || sb.next_lease >= kFirstBlockLease ||
                    lease_high_water(dir, sb) >= kFirstBlockLease;
  if (held) {
    throw std::runtime_error("this data directory has no lease authority on record but held a lease block (N2): "
                             "it never adopts one; reseed it from a verified peer");
  }
}

}  // namespace

struct EngineState {
  EngineHooks hooks;
  std::vector<ShardStats> final_stats;
  // The application's poll hook (a network front end) runs only once every
  // shard has recovered.
  std::atomic<bool> serving{false};
  // A newer primary of this group exists: every shard withdraws from the
  // data plane (Shard::withdraw).
  std::atomic<bool> fenced{false};
  // Some shard has a replication sender (Engine::replicating).
  std::atomic<bool> replicating{false};
  // Slot moves (docs/MIGRATION.md): each slot's phase here, and the newest
  // placement epoch seen on a node link.
  std::array<std::atomic<u8>, kSlots> phases{};
  std::atomic<u64> epoch_hint{0};
  // Published gauges (include/snc/gauges.h, S0): one block per shard, and
  // the node's checkpoint.
  std::unique_ptr<ShardGauges[]> gauges;
  NodeCkptGauges node_ckpt;
  // S4 (docs/S4_SYNC_TOKENS.md): K for this Engine's lifetime.
  explicit EngineState(u32 sync_tokens_k) : sync_tokens(sync_tokens_k) {}
  SyncTokens sync_tokens;
  std::unique_ptr<FollowupBoard> intake;  // D.1, one per Engine
  // D.2 (docs/CROSS_NODE_EXCHANGE_DESIGN.md 2.1): the links incarnation
  // generation, and the data directory's lock (invariant M).
  std::unique_ptr<LinksGeneration> links_gen;
  repl::NodeHistory history;
  repl::NodeAuthority authority;
  repl::NodeTerm node_term;
  std::atomic<u16> unproven{0};  // Shard::ReplicaConfig::unproven
  int dir_lock = -1;
  ~EngineState() {
    if (dir_lock >= 0) ::close(dir_lock);
  }
};

// An Engine's state is owned by the Engine (Engine::state_), not by a file
// static: a process that exits with an Engine still running must not free
// state its shard threads still read (review PR #77 section 9;
// docs/S3_WRITEBACK.md section 10). Shard threads reach it only through
// the hooks set up in the constructor.

// ---- Lifecycle (S3.2, docs/ENGINE_LIFECYCLE.md) ---------------------------------------

namespace {
// The engines whose permit (or lifecycle step) this thread holds, innermost
// last. A permit nested inside another for the same engine, at any depth
// (also across another engine's operation in between: A -> B -> A), is
// granted without counting again: the outer one already keeps stop()
// waiting, so nested Engine calls (seal_slot -> wait_lsn -> slot_report,
// promote -> update_placement, recovery -> checkpoint) can neither
// self-deadlock nor be refused half-way. Permits are RAII, so the stack
// unwinds in order.
struct HeldEngines {
  static constexpr int kMax = 16;
  const Engine* e[kMax];
  int n = 0;
  bool holds(const Engine* x) const {
    for (int i = 0; i < n; ++i)
      if (e[i] == x) return true;
    return false;
  }
  void push(const Engine* x) {
    if (n == kMax) {
      std::fprintf(stderr, "snc: Engine operations nested deeper than %d engines\n", kMax);
      std::abort();
    }
    e[n++] = x;
  }
  void pop() { --n; }
};
thread_local HeldEngines tl_held;
std::atomic<bool> g_debug_park_ops{false};
std::atomic<u32> g_debug_ops_parked{0};
std::atomic<bool> g_debug_park_start{false};
std::atomic<bool> g_debug_start_parked{false};
std::atomic<void (*)(const Engine&)> g_debug_op_hook{nullptr};
std::atomic<bool> g_debug_park_promote{false};
std::atomic<int> g_debug_hold_adoption{0}, g_debug_adoption_held{0};
std::atomic<bool> g_debug_promote_parked{false};
std::atomic<bool> g_debug_promote_at_control{false};
}  // namespace

const char* lifecycle_name(Lifecycle l) {
  switch (l) {
    case Lifecycle::CONSTRUCTED: return "constructed";
    case Lifecycle::STARTING: return "starting";
    case Lifecycle::RUNNING: return "running";
    case Lifecycle::STOPPING: return "stopping";
    case Lifecycle::STOPPED: return "stopped";
    case Lifecycle::FAILED: return "failed";
  }
  return "?";
}

// An operation permit: granted only while RUNNING (or nested in one this
// thread holds, or inside start()/stop() on their own thread). While any
// is held, stop() waits before stopping the runtime. Refused: the
// operation returns its "not running" result at once and touches no shard.
class Engine::Op {
 public:
  explicit Op(const Engine& e) : e_(e) {
    if (tl_held.holds(&e)) {
      ok_ = true;  // nested (or the lifecycle owner's own call)
      return;
    }
    {
      std::lock_guard<std::mutex> g(e.life_mu_);
      if (e.life_ != Lifecycle::RUNNING) return;
      ++e.active_ops_;
    }
    ok_ = counted_ = true;
    tl_held.push(&e);
    if (auto* hook = g_debug_op_hook.load(std::memory_order_relaxed)) hook(e);  // tests only
    if (g_debug_park_ops.load(std::memory_order_relaxed)) {  // tests only
      g_debug_ops_parked.fetch_add(1);
      while (g_debug_park_ops.load()) std::this_thread::sleep_for(std::chrono::milliseconds(1));
      g_debug_ops_parked.fetch_sub(1);
    }
  }
  ~Op() {
    if (!counted_) return;
    tl_held.pop();
    std::lock_guard<std::mutex> g(e_.life_mu_);
    if (--e_.active_ops_ == 0) e_.life_cv_.notify_all();
  }
  Op(const Op&) = delete;
  Op& operator=(const Op&) = delete;
  explicit operator bool() const { return ok_; }

 private:
  const Engine& e_;
  bool ok_ = false, counted_ = false;
};

// start() and stop() on their own thread: the internal calls they make
// (recovery, release of follow-ups, the final pause) pass the gate, since
// no other operation can be inside (STARTING admits none; STOPPING waited
// for all to leave).
class Engine::OwnerScope {
 public:
  explicit OwnerScope(const Engine& e) { tl_held.push(&e); }
  ~OwnerScope() { tl_held.pop(); }
  OwnerScope(const OwnerScope&) = delete;
  OwnerScope& operator=(const OwnerScope&) = delete;
};

void Engine::require_op() const {
  if (!tl_held.holds(this)) {
    std::fprintf(stderr, "snc: shard work submitted outside an Engine operation permit (lifecycle %s)\n",
                 lifecycle_name(lifecycle()));
    std::abort();
  }
}

void Engine::run_on_all_(const std::function<void(u16)>& fn) const {
  require_op();
  rt_->run_on_all(fn);
}

void Engine::submit_(u16 shard, std::function<void()> fn) const {
  require_op();
  rt_->submit(shard, std::move(fn));
}

Lifecycle Engine::lifecycle() const {
  std::lock_guard<std::mutex> g(life_mu_);
  return life_;
}

void Engine::debug_park_ops(bool on) { g_debug_park_ops.store(on); }
u32 Engine::debug_ops_parked() { return g_debug_ops_parked.load(); }
void Engine::debug_park_start(bool on) { g_debug_park_start.store(on); }
bool Engine::debug_start_parked() { return g_debug_start_parked.load(); }
void Engine::debug_op_hook(void (*fn)(const Engine&)) { g_debug_op_hook.store(fn); }
void Engine::debug_hold_adoption(int at) { g_debug_hold_adoption.store(at); }
int Engine::debug_adoption_held() { return g_debug_adoption_held.load(); }
static void debug_hold_adoption_at(int at) {
  if (g_debug_hold_adoption.load() != at) return;
  g_debug_adoption_held.store(at);
  while (g_debug_hold_adoption.load() == at) std::this_thread::sleep_for(std::chrono::milliseconds(1));
  g_debug_adoption_held.store(0);
}
void Engine::debug_park_promote(bool on) { g_debug_park_promote.store(on); }
bool Engine::debug_promote_parked() { return g_debug_promote_parked.load(); }
bool Engine::debug_promote_at_control() { return g_debug_promote_at_control.load(); }

// ---- Data plane (S3.3, docs/ENGINE_LIFECYCLE.md section 9) ----------------------------
// A lease counts like an operation permit (active_ops_), so stop() waits for
// it; it is not tied to a thread (no nesting mark), so it can be moved and
// used from shard threads while it lives.
Engine::DataPlane Engine::data_plane() {
  std::lock_guard<std::mutex> g(life_mu_);
  if (life_ != Lifecycle::RUNNING) return DataPlane(nullptr);
  ++active_ops_;
  return DataPlane(this);
}

void Engine::DataPlane::release() {
  if (e_ == nullptr) return;
  const Engine* e = e_;
  e_ = nullptr;
  std::lock_guard<std::mutex> g(e->life_mu_);
  if (--e->active_ops_ == 0) e->life_cv_.notify_all();
}

Engine::DataPlane& Engine::DataPlane::operator=(DataPlane&& o) noexcept {
  if (this != &o) {
    release();
    e_ = o.e_;
    o.e_ = nullptr;
  }
  return *this;
}

static void refused_lease() {
  std::fprintf(stderr, "snc: data-plane work submitted through a refused or released lease\n");
  std::abort();
}

void Engine::DataPlane::submit(u16 shard, std::function<void()> fn) const {
  if (e_ == nullptr) refused_lease();
  e_->rt_->submit(shard, std::move(fn));
}

void Engine::DataPlane::run_on_all(const std::function<void(u16)>& fn) const {
  if (e_ == nullptr) refused_lease();
  if (current_shard() != nullptr) {  // it would wait for its own shard
    std::fprintf(stderr, "snc: DataPlane::run_on_all called from a shard thread\n");
    std::abort();
  }
  e_->rt_->run_on_all(fn);
}

// ---- Superblock view (S3.3) -----------------------------------------------------------
void Engine::publish_sb_() {
  std::lock_guard<std::mutex> g(sb_view_mu_);
  sb_view_ = SbView{sb_.lease_lo, sb_.lease_hi, sb_.lease_authority};
  state_->node_term.now.store(sb_.term);
}

void Engine::commit_superblock_() {
  write_superblock(cfg_.data_dir, sb_);
  publish_sb_();
}

u64 Engine::term() const { return state_->node_term.now.load(); }

u64 Engine::lineage() const {
  std::lock_guard<std::mutex> g(sb_view_mu_);
  return sb_view_.authority;
}

std::pair<u64, u64> Engine::lease_block() const {
  std::lock_guard<std::mutex> g(sb_view_mu_);
  return {sb_view_.lease_lo, sb_view_.lease_hi};
}

Engine::Engine(const Config& cfg) : cfg_(cfg) {
  role_.store(cfg.standby ? Role::STANDBY : Role::PRIMARY);
  // Validation only (docs/S3_WRITEBACK.md section 8): SNC_CKPT_IO=legacy or
  // dsync overrides Config::ckpt_io_dsync, so a whole test suite can run on
  // either write path without editing every test's config. Announced on
  // stderr whenever it applies; anything else is refused.
  if (const char* e = std::getenv("SNC_CKPT_IO"); e != nullptr && e[0] != '\0') {
    const std::string v = e;
    if (v != "legacy" && v != "dsync") throw std::invalid_argument("SNC_CKPT_IO must be legacy or dsync");
    cfg_.ckpt_io_dsync = v == "dsync";
    std::fprintf(stderr, "snc: SNC_CKPT_IO=%s overrides ckpt_io\n", v.c_str());
  }
  // Validation only (S4, docs/S4_SYNC_TOKENS.md): SNC_CKPT_SYNC_TOKENS=K
  // overrides Config::ckpt_sync_tokens the same way, so a whole suite can
  // run under a bound. Announced; anything but a number is refused.
  if (const char* e = std::getenv("SNC_CKPT_SYNC_TOKENS"); e != nullptr && e[0] != '\0') {
    char* end = nullptr;
    const unsigned long k = std::strtoul(e, &end, 10);
    if (e[0] < '0' || e[0] > '9' || *end != '\0' || k > kMaxShards) throw std::invalid_argument("SNC_CKPT_SYNC_TOKENS must be 0..256");
    cfg_.ckpt_sync_tokens = static_cast<u32>(k);
    std::fprintf(stderr, "snc: SNC_CKPT_SYNC_TOKENS=%lu overrides ckpt_sync_tokens\n", k);
  }
  // Validation only (D.1, docs/FOLLOWUP_INTAKE_DESIGN.md): run a whole suite
  // under other intake values without editing every test's config.
  // SNC_FOLLOWUP_INTAKE=off turns every D.1 gate off; SNC_FOLLOWUP_WINDOW,
  // SNC_EXCHANGE_BUDGET and SNC_LINK_HOLD_MAX set W, X and L. Announced;
  // anything else is refused.
  auto env_u32 = [](const char* name, u32 max, u32& out) {
    const char* e = std::getenv(name);
    if (e == nullptr || e[0] == '\0') return;
    char* end = nullptr;
    const unsigned long v = std::strtoul(e, &end, 10);
    if (e[0] < '0' || e[0] > '9' || *end != '\0' || v > max) {
      throw std::invalid_argument(std::string(name) + " must be a number 0.." + std::to_string(max));
    }
    out = static_cast<u32>(v);
    std::fprintf(stderr, "snc: %s=%lu overrides the configured value\n", name, v);
  };
  if (const char* e = std::getenv("SNC_FOLLOWUP_INTAKE"); e != nullptr && e[0] != '\0') {
    const std::string v = e;
    if (v != "off" && v != "on") throw std::invalid_argument("SNC_FOLLOWUP_INTAKE must be on or off");
    const bool on = v == "on";
    cfg_.followup_wal_gate = cfg_.exchange_gate = cfg_.owner_followup_gate = on;
    if (!on) cfg_.followup_window = cfg_.link_hold_max = 0;
    if (!on) cfg_.xnode_accounting = false;
    std::fprintf(stderr, "snc: SNC_FOLLOWUP_INTAKE=%s overrides the follow-up intake gates\n", v.c_str());
  }
  env_u32("SNC_FOLLOWUP_WINDOW", 1u << 20, cfg_.followup_window);
  env_u32("SNC_EXCHANGE_BUDGET", 1u << 24, cfg_.exchange_budget);
  env_u32("SNC_LINK_HOLD_MAX", 1u << 24, cfg_.link_hold_max);
  if (const char* e = std::getenv("SNC_XNODE_ACCOUNTING"); e != nullptr && e[0] != '\0') {
    const std::string v = e;
    if (v != "off" && v != "on") throw std::invalid_argument("SNC_XNODE_ACCOUNTING must be on or off");
    cfg_.xnode_accounting = v == "on";
    std::fprintf(stderr, "snc: SNC_XNODE_ACCOUNTING=%s overrides cross-node accounting\n", v.c_str());
  }
  register_session_type();
  register_slot_state_type();
  if (cfg_.exchange_gate && cfg_.exchange_budget == 0) {
    throw std::invalid_argument("follow-up intake: exchange_budget must be at least 1 (exchange_gate false disables it)");
  }
  if (cfg_.followup_wal_gate && cfg_.followup_wal_cap_bytes != 0) {
    u64 rmax = 0;
    for (const TypeDescriptor& t : registry().types()) rmax = std::max<u64>(rmax, record_size(t.max_size));
    if (cfg_.followup_wal_cap_bytes < cfg_.wal_buffer_budget_bytes + 2 * rmax) {
      throw std::invalid_argument("follow-up intake: followup_wal_cap_bytes must be at least wal_buffer_budget_bytes + R");
    }
  }
  RuntimeConfig& rc = cfg_.runtime;
  if (rc.pages != PageMode::SMALL && rc.heap_reserve_bytes == 0) {
    // Room for the expected objects at 512 B each (docs/HUGEPAGES.md);
    // anything beyond it spills to normal pages.
    const u64 per_shard = cfg.expected_objects / (rc.n_shards ? rc.n_shards : 1);
    rc.heap_reserve_bytes = std::max<u64>(per_shard * 512, 256ull << 20);
  }
  {
    ckpt::PacerConfig p;
    p.walk_min_ns = cfg.ckpt_walk_min_ns;
    p.walk_max_ns = cfg.ckpt_walk_max_ns;
    p.walk_ceiling_ns = cfg.ckpt_walk_ceiling_ns;
    p.walk_step_ns = cfg.ckpt_walk_step_ns;
    p.update_ns = cfg.ckpt_pace_update_ns;
    p.wal_high_pct = cfg.ckpt_wal_high_pct;
    p.wal_low_pct = cfg.ckpt_wal_low_pct;
    p.backlog_high_pct = cfg.ckpt_backlog_high_pct;
    p.backlog_low_pct = cfg.ckpt_backlog_low_pct;
    p.target_ns = cfg.ckpt_target_ms * 1'000'000;
    p.max_age_ns = cfg.ckpt_max_age_ms * 1'000'000;
    p.warn_pct = cfg.ckpt_warn_pct;
    if (!ckpt::valid(p) || cfg.ckpt_walk_batch == 0 || cfg.ckpt_target_ms > (1ull << 40) ||
        cfg.ckpt_max_age_ms > (1ull << 40)) {
      throw std::invalid_argument(
          "checkpoint pacing: need 1 <= walk_min <= walk_max <= walk_ceiling <= 60 s, 1 <= step <= 60 s, "
          "update <= 60 s, batch >= 1, low < high for each pressure signal, 1 <= warn_pct <= 100, "
          "target <= max age");
    }
    if (cfg_.ckpt_write_window < 1 || cfg_.ckpt_write_window > kMaxCkptWriteWindow) {
      throw std::invalid_argument("checkpoint writeback: need 1 <= ckpt_write_window <= 64");
    }
    if (cfg_.ckpt_sync_tokens > kMaxShards) {
      throw std::invalid_argument("checkpoint sync tokens: need 0 (unlimited) <= ckpt_sync_tokens <= 256");
    }
  }
  shards_.assign(cfg.runtime.n_shards, nullptr);
  slots_ = SlotMap::make_default(cfg.runtime.n_shards);
  {
    // D.2 (2.10): the timers' ordering is enforced; their values are not.
    const Config& c = cfg_;
    if (!(c.xnode_hb_ms > 0 && c.xnode_hb_ms < c.xnode_dead_ms && c.xnode_dead_ms < c.xnode_release_ms &&
          c.xnode_dead_ms >= 3 * c.xnode_hb_ms && c.xnode_block_ms >= c.xnode_dead_ms)) {
      throw std::invalid_argument(
          "node-link timers: need 0 < T_hb < T_dead < T_release, T_dead >= 3 T_hb and T_block >= T_dead "
          "(xnode_hb_ms " + std::to_string(c.xnode_hb_ms) + ", xnode_dead_ms " + std::to_string(c.xnode_dead_ms) +
          ", xnode_release_ms " + std::to_string(c.xnode_release_ms) + ", xnode_block_ms " +
          std::to_string(c.xnode_block_ms) + ")");
    }
  }
  if (!cfg.cluster.empty()) {
    if (cfg.group_id >= cfg.cluster.size() || cfg.member >= cfg.cluster[cfg.group_id].members.size() ||
        cfg.cluster[cfg.group_id].n_shards != cfg.runtime.n_shards) {
      throw std::invalid_argument(
          "cluster: group_id or member out of range, or the group's shard count is not runtime.n_shards");
    }
    if (cfg.cluster_slots.empty()) {
      cluster_ = ClusterMap::make(cfg.cluster);
      cluster_.epoch = cfg.cluster_epoch;
    } else {
      if (cfg.cluster_slots.size() != kSlots) throw std::invalid_argument("cluster: cluster_slots needs every slot");
      std::array<u8, kSlots> a;
      std::copy(cfg.cluster_slots.begin(), cfg.cluster_slots.end(), a.begin());
      cluster_ = ClusterMap::assign(cfg.cluster, a, cfg.cluster_epoch);
    }
    if (!cfg.cluster_arrived.empty()) {
      if (cfg.cluster_arrived.size() != kSlots) throw std::invalid_argument("cluster: cluster_arrived needs every slot");
      std::copy(cfg.cluster_arrived.begin(), cfg.cluster_arrived.end(), cluster_.arrived.begin());
    }
  }
  state_ = std::make_unique<EngineState>(cfg_.ckpt_sync_tokens);
  state_->final_stats.assign(cfg.runtime.n_shards, ShardStats{});
  state_->gauges = std::make_unique<ShardGauges[]>(cfg.runtime.n_shards);
  state_->hooks = EngineHooks{&cfg_, &shards_, &state_->final_stats, &slots_, 1, &cluster_, &state_->serving, &state_->fenced,
                               &state_->replicating, state_->phases.data(), &state_->epoch_hint,
                               state_->gauges.get(), &state_->sync_tokens, nullptr, &state_->links_gen};
  state_->intake = std::make_unique<FollowupBoard>(cfg.runtime.n_shards);
  state_->hooks.intake = state_->intake.get();
  ShardHooks h;
  h.init = hook_init;
  h.on_message = hook_message;
  if (cfg_.prefetch) h.on_batch = hook_batch;
  h.poll = hook_poll;
  h.quiesced = hook_quiesced;
  h.fini = hook_fini;
  h.user = &state_->hooks;
  rt_ = std::make_unique<NativeRuntime>(cfg_.runtime, h);
}

Engine::~Engine() {
  stop();
  rt_.reset();
  state_.reset();
}

namespace {
std::atomic<u64 (*)()> g_debug_boot_clock{nullptr};

u64 boot_ns() {
  if (auto* f = g_debug_boot_clock.load(std::memory_order_relaxed)) return f();  // tests only
  timespec t{};
  ::clock_gettime(CLOCK_BOOTTIME, &t);
  return static_cast<u64>(t.tv_sec) * 1'000'000'000ull + static_cast<u64>(t.tv_nsec);
}
}  // namespace

void Engine::debug_boot_clock(u64 (*fn)()) { g_debug_boot_clock.store(fn); }

void Engine::start() {
  {
    std::unique_lock<std::mutex> lk(life_mu_);
    if (life_ == Lifecycle::STARTING) {  // another thread is starting it
      life_cv_.wait(lk, [&] { return life_ != Lifecycle::STARTING; });
    }
    if (life_ == Lifecycle::RUNNING) return;
    if (life_ != Lifecycle::CONSTRUCTED) {
      throw std::logic_error(std::string("Engine::start: restart is not supported (state ") +
                             lifecycle_name(life_) + "); construct a new Engine");
    }
    life_ = Lifecycle::STARTING;
  }
  if (g_debug_park_start.load()) {  // tests only (L7)
    g_debug_start_parked.store(true);
    while (g_debug_park_start.load()) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    g_debug_start_parked.store(false);
  }
  // The starting thread owns the engine until RUNNING: its internal calls
  // (recovery's checkpoint, stats, release_emits) pass as nested.
  OwnerScope own(*this);
  try {
    start_();
    serving_since_ns_ = boot_ns();
  } catch (...) {
    // A failed start: FAILED admits no operation (the engine may be half
    // up: recovered shards with follow-ups held, not serving) and no
    // second start (the first one already changed in-memory state). Only
    // stop() or the destructor, which tear down whatever came up.
    std::lock_guard<std::mutex> g(life_mu_);
    life_ = Lifecycle::FAILED;
    life_cv_.notify_all();
    throw;
  }
  std::lock_guard<std::mutex> g(life_mu_);
  life_ = Lifecycle::RUNNING;
  life_cv_.notify_all();
}

void Engine::start_() {
  // This thread starts the shard workers, which inherit its CPUs and pin
  // themselves within them: threads the shards start later go back to this
  // set (docs/CPU_PLACEMENT_R1.md D1).
  process_cpus_.clear();
  cpu_set_t set;
  CPU_ZERO(&set);
  if (sched_getaffinity(0, sizeof(set), &set) == 0) {
    for (int c = 0; c < CPU_SETSIZE; ++c) {
      if (CPU_ISSET(c, &set)) process_cpus_.push_back(c);
    }
  }
  // LB-1, LB-2 (docs/AFR_LEASE_BLOCKS_FIRST_START.md): every node mints only
  // from lease blocks of the one lease authority it names, so an issued ID
  // never names a different object.
  if (!cfg_.lease_blocks || cfg_.lease_authority == 0) {
    throw std::runtime_error("no named lease authority: an SNC node mints only from lease blocks of the lease "
                             "authority it names (--lease-authority)");
  }
  if (cfg_.data_dir.empty()) {
    // In-memory mode: no WAL, every state is durable at once; each start
    // takes a fresh block, so an ID from before a restart is not found.
    // Node links need a links generation from somewhere (D.2, 2.1).
    u64 hi = 0;
    sb_.lease_authority = take_lease_block(cfg_.runtime.n_shards, state_->hooks.lease_base, hi);
    sb_.lease_lo = state_->hooks.lease_base;  // for HEALTH and STATUS (refound reads it)
    sb_.lease_hi = hi;
    publish_sb_();
    if (!cfg_.cluster.empty()) open_links_generation_(/*fresh=*/true);
    rt_->start();
    running_ = true;
    state_->serving = true;
    return;
  }
  start_ns_ = repl::lease_now();
  recover();
  // Follow-ups were held while shards recovered: one shard's would otherwise
  // reach another still recovering, run there before its WAL is open, and
  // be acted on as durable though never logged (a lost credit).
  if (!cfg_.hold_emits) release_emits_();
  state_->serving = true;
  if (cfg_.placement_fetch && !cfg_.cluster.empty()) {
    watcher_stop_ = false;
    watcher_ = std::thread([this] { watch_placement(); });
  }
  if (standby_()) {
    adopter_ = std::thread([this] {
      for (u64 seen = 0;;) {
        state_->node_term.wanted.wait(seen);
        const u64 term = state_->node_term.wanted.load();
        if (term > kMaxTerm) return;  // stop()
        if (adopt_term(term)) seen = term;
        else std::this_thread::sleep_for(std::chrono::milliseconds(5));  // still starting
      }
    });
  }
}

// A standby takes on the term of the primary it follows (AFR-R-60, rule R4).
// Not on a shard's thread: a checkpoint holds these locks while it waits for
// every shard.
bool Engine::adopt_term(u64 term) {
  Op op(*this);
  if (!op) return false;
  debug_hold_adoption_at(1);
  std::lock_guard<std::mutex> control(control_mu_);
  if (!standby_() || term <= sb_.term) return true;
  const u64 old = sb_.term;
  {
    std::lock_guard<std::mutex> g(seed_->mu);
    sb_.term = term;
    ++sb_.generation;
    write_superblock(cfg_.data_dir, sb_);
  }
  // Every shard has left the older primary before any answers the new one.
  run_on_all_([&](u16) { current_shard()->adopt_term(term); });
  debug_hold_adoption_at(2);
  publish_sb_();
  std::fprintf(stderr, "snc: standby: adopted its primary's term %llu (was %llu)\n", (unsigned long long)term,
               (unsigned long long)old);
  return true;
}

// Follow-ups queued on any shard or still in a ring, and emitted so far.
// `run` is Engine::run_on_all_ (the caller holds a permit).
template <class Run>
static void emit_totals(const Run& run, u64& in_flight, u64& emitted) {
  std::atomic<u64> queued{0}, sent{0}, received{0}, e{0};
  run([&](u16) {
    Shard* s = current_shard();
    queued += s->emits_in_flight() + (s->resume_pending() ? 1 : 0);  // a resume pass may emit more
    sent += s->emits_sent();
    received += s->emits_received();
    e += s->stats().emits;
  });
  in_flight = queued + (sent - received);
  emitted = e;
}

void Engine::release_emits() {
  Op op(*this);
  if (!op) return;  // not running: nothing to release
  release_emits_();
}

void Engine::release_emits_() {
  run_on_all_([](u16) { current_shard()->pause_emits(false); });
}

bool Engine::wait_emits(double timeout_s) {
  Op op(*this);
  if (!op) return false;
  const auto t0 = std::chrono::steady_clock::now();
  u64 last = ~u64{0};
  while (since(t0) < timeout_s) {
    // The shards are sampled one at a time, so a follow-up can move between
    // two of them unseen; two idle rounds with nothing emitted between them
    // cannot both miss it.
    u64 in_flight, emitted;
    emit_totals([this](const std::function<void(u16)>& f) { run_on_all_(f); }, in_flight, emitted);
    if (in_flight == 0 && emitted == last) return true;
    last = in_flight == 0 ? emitted : ~u64{0};
    std::this_thread::sleep_for(std::chrono::milliseconds(1));
  }
  return false;
}

void Engine::stop() {
  // docs/ENGINE_LIFECYCLE.md. Operations already inside (a checkpoint, a
  // slot move, stats, ...) finish first: no waiter is abandoned, no shard
  // stops under one, a checkpoint commits fully (review PR #77 section 11,
  // PR #78 section 11). Shard-side I/O is then drained by the runtime's
  // quiesce: a shard stops only with no checkpoint active and no I/O in
  // flight.
  if (tl_held.holds(this)) {
    std::fprintf(stderr, "snc: Engine::stop() called from inside an Engine operation (would wait for itself)\n");
    std::abort();
  }
  if (current_shard() != nullptr) {
    std::fprintf(stderr, "snc: Engine::stop() called from a shard thread (would wait for itself)\n");
    std::abort();
  }
  {
    std::unique_lock<std::mutex> lk(life_mu_);
    life_cv_.wait(lk, [&] { return life_ != Lifecycle::STARTING && life_ != Lifecycle::STOPPING; });
    // Never started, or already stopped: nothing to do. FAILED: tear down
    // what the failed start brought up (no operation can be inside).
    if (life_ != Lifecycle::RUNNING && life_ != Lifecycle::FAILED) return;
    life_ = Lifecycle::STOPPING;  // from here no operation enters
  }
  // Threads of the engine's own that enter operations are told to finish
  // (the placement watcher's next refresh is refused anyway).
  watcher_stop_ = true;
  state_->node_term.want(~u64{0});
  if (seed_) seed_->stop = true;
  {
    std::unique_lock<std::mutex> lk(life_mu_);
    // Bounded or deliberate waits only (section 6 of the S3.2 review
    // table); after 5 s, say what stop waits for (an operation, or a
    // data-plane lease, perhaps held by the thread calling stop).
    if (!life_cv_.wait_for(lk, std::chrono::seconds(5), [&] { return active_ops_ == 0; })) {
      std::fprintf(stderr, "snc: stop() waiting for %u operation(s) or data-plane lease(s)\n", active_ops_);
      life_cv_.wait(lk, [&] { return active_ops_ == 0; });
    }
  }
  OwnerScope own(*this);  // this thread's internal shard calls below
  if (watcher_.joinable()) watcher_.join();
  if (adopter_.joinable()) adopter_.join();
  if (seed_ && seed_->thread.joinable()) {
    seed_->thread.join();
    ::close(seed_->listen_fd);
  }
  // Stop dispatching follow-ups and let the ones already sent to another
  // shard come back, so no shard waits on a response from a stopped one.
  // Paused shards still run follow-ups that arrive; wait until every one
  // sent has arrived, so none is left in a ring.
  if (running_) {  // false only after a start that failed before the runtime came up
    run_on_all_([](u16) { current_shard()->pause_emits(true); });
    while (true) {
      std::atomic<u64> sent{0}, received{0};
      run_on_all_([&](u16) {
        sent += current_shard()->emits_sent();
        received += current_shard()->emits_received();
      });
      if (sent == received) break;
      std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    rt_->stop();  // shards quiesce first: WAL flushed, waiters released
    running_ = false;
  }
  spares_.reset();  // after the shards: their WAL streams hold a pointer to it
  if (state_->dir_lock >= 0) {  // invariant M: released only once nothing runs
    ::close(state_->dir_lock);
    state_->dir_lock = -1;
  }
  std::lock_guard<std::mutex> g(life_mu_);
  life_ = Lifecycle::STOPPED;
  life_cv_.notify_all();
}

// D.2 (docs/CROSS_NODE_EXCHANGE_DESIGN.md 2.1): where links incarnations
// come from. Throws when the generation cannot be trusted (missing in a
// directory with state, truncated, corrupt): the engine refuses to start.
void Engine::open_links_generation_(bool fresh) {
  if (state_->links_gen) return;
  if (cfg_.links_generation_test) {
    state_->links_gen = LinksGeneration::test_allocator();
    return;
  }
  std::string path = cfg_.links_generation_file;
  if (path.empty() && !cfg_.data_dir.empty()) path = cfg_.data_dir + "/links_generation";
  if (path.empty()) {
    std::fprintf(stderr, "snc: no links generation (no data directory, no --links-generation-file): "
                         "node links stay closed\n");
    return;
  }
  // An explicit file takes its own lock (2.1); the data directory's file is
  // covered by the data-directory lock this engine already holds (invariant
  // M, taken in recover() before this runs).
  const bool explicit_file = !cfg_.links_generation_file.empty();
  u64 before = 0;
  for (const std::string& d : cfg_.links_goes_on_from) {
    before = std::max(before, LinksGeneration::last_in(d + "/links_generation").value_or(0));
  }
  state_->links_gen = LinksGeneration::open_file(path, fresh, cfg_.links_generation_min, explicit_file, before);
}

// Shard s's replication settings, as standby or as primary.
static Shard::ReplicaConfig replica_config(const Engine::Config& cfg_, const SlotMap& slots,
                                           const Uuid& uuid_, u64 term, u16 s, bool standby,
                                           const std::atomic<bool>* gate, const WitnessRecord* record,
                                           const std::vector<int>& cpus,
                                           repl::NodeHistory* history, repl::NodeAuthority* authority) {
  const u16 n = cfg_.runtime.n_shards;
  const u32 crc = repl::slot_map_crc(slots);
  Shard::ReplicaConfig rc;
  if (standby) {
    rc.standby = true;
    rc.receiver.host = cfg_.standby_host;
    rc.receiver.port = static_cast<u16>((cfg_.standby_port ? cfg_.standby_port : cfg_.replica_port) + s);
    rc.receiver.uuid = uuid_;
    rc.receiver.shard = s;
    rc.receiver.n_shards = n;
    rc.receiver.slot_crc = crc;
    rc.receiver.term = term;
    rc.receiver.lease_ns = u64{cfg_.standby_read_lease_ms} * 1'000'000;
    rc.receiver.history = history;
    rc.receiver.authority = authority;
  } else if (!cfg_.replica_host.empty() && (!standby || cfg_.standby_port != 0)) {
    rc.primary = true;
    rc.sender.host = cfg_.replica_host;
    rc.sender.name = cfg_.replica_name;
    rc.sender.port = static_cast<u16>(cfg_.replica_port + s);
    rc.sender.uuid = uuid_;
    rc.sender.shard = s;
    rc.sender.n_shards = n;
    rc.sender.slot_crc = crc;
    rc.sender.retain_bytes = cfg_.replica_retain_bytes;
    rc.sender.catchup_bytes_per_s = cfg_.replica_catchup_bytes_per_s;
    rc.sender.reader_cpus = cpus;
    rc.sender.term = term;
    rc.sender.history = history->id;
    rc.sender.lease_authority = cfg_.lease_authority;
    rc.sender.authority = authority;
    rc.sync = cfg_.replica_sync;
    rc.timeout_ns = u64{cfg_.replica_timeout_ms} * 1'000'000;
    rc.sender.ack_timeout_ns = rc.timeout_ns;
    if (cfg_.replica_degrade_gated) {
      rc.degrade_gate = gate;
      rc.record = record;
    }
  }
  return rc;
}

[[noreturn]] static void refuse_cluster_remap(const std::string& dir, u16 has, u16 group) {
  throw std::runtime_error("cluster: data directory " + dir + " holds " + std::to_string(has) +
                           " shards, but its group has " + std::to_string(group) +
                           "; refusing to remap a cluster member's state (docs/SHARD_COUNT_D3.md)");
}

void Engine::recover() {
  const auto t0 = std::chrono::steady_clock::now();
  const std::string& dir = cfg_.data_dir;
  const u16 n = cfg_.runtime.n_shards;
  recovery_ = RecoveryReport{};
  // N1: checked before anything is written, and again where the superblock is created.
  const bool supplied = cfg_.init && !standby_() && cfg_.init_uuid != Uuid{} && !cfg_.init_uuid_from_map;
  const auto refuse_supplied = [] {
    throw std::runtime_error("a new primary's space UUID is generated, or comes from the --control placement map, "
                             "never supplied (N1): start it without one, then start its standby with the UUID it "
                             "reports");
  };
  if (supplied && !read_superblock(dir)) refuse_supplied();

  // 0. The role (docs/MIGRATION_FAIL_CLOSED.md 4.3). A standby says so on
  // disk before any replica record or seed can land here: from then on
  // this directory may hold a lossy prefix, until a promotion's start
  // barrier completes.
  make_dirs(dir);
  // Invariant M (D.2, docs/CROSS_NODE_EXCHANGE_DESIGN.md 2.1): one engine
  // per data directory, held until stop.
  if (state_->dir_lock < 0) {
    state_->dir_lock = lock_data_dir(dir);
    if (cfg_.locked) cfg_.locked();
  }
  io_fence_start(dir, cfg_.io_fence_adopt, cfg_.io_fence_wait_ms);
  DirRole role = read_role(dir);
  using Adopt = Config::AdoptRole;
  // --adopt-role (docs/LEGACY_ROLE.md) is checked before anything is
  // written: it names the role of an untracked (legacy) directory, never
  // overrides a role on record, and a standby is adopted only to run as one.
  if (cfg_.adopt_role != Adopt::NONE) {
    const DirRole want = cfg_.adopt_role == Adopt::PRIMARY ? DirRole::PRIMARY : DirRole::STANDBY;
    if (want == DirRole::PRIMARY && standby_()) {
      throw std::runtime_error("--adopt-role primary contradicts --standby");
    }
    if (want == DirRole::STANDBY && !standby_()) {
      throw std::runtime_error("--adopt-role standby needs --standby (it adopts the directory to run as a standby)");
    }
    const std::optional<Superblock> pre = read_superblock(dir);
    if (!pre) throw std::runtime_error("--adopt-role: " + dir + " has no superblock (nothing to adopt)");
    const bool untracked = role == DirRole::MISSING && !(pre->flags & kSbRoleTracked);
    if (!untracked && role != want) {
      throw std::runtime_error(std::string("--adopt-role ") + role_name(want) + ": data directory " + dir +
                               " already has role " + role_name(role) + " (a recorded role is never overridden)");
    }
  }
  // A cluster member's shard count is its group's (snc_server takes it from
  // the --cluster list or the placement map): a directory that already holds
  // another count is refused here, before the role file or anything else in
  // it is written, not remapped (docs/SHARD_COUNT_D3.md). Step 3 checks
  // again, for a directory seeded below.
  if (!cfg_.cluster.empty()) {
    if (const std::optional<Superblock> pre = read_superblock(dir); pre && pre->active_ckpt != 0) {
      const std::optional<Manifest> pm = read_manifest(dir, pre->active_ckpt);
      if (pm && pm->n_shards != cfg_.runtime.n_shards) refuse_cluster_remap(dir, pm->n_shards, cfg_.runtime.n_shards);
    }
  }
  // R-RL-2 (docs/AFR_ROLE_LOSS_R_RL2_IMPL.md): authority evidence never
  // outlives an entry into the standby role. AFR-R-45: done just before the
  // first write (a seed, or the superblock commit), so a refused start
  // leaves the directory as it was.
  const bool entering = standby_() && role != DirRole::STANDBY;
  bool role_written = false;
  const auto enter_standby = [&] {
    if (!standby_() || role_written) return;
    role_written = true;
    if (entering) remove_lease_authority(dir);
    if (entering && cfg_.debug_role_crash == 1) ::_exit(9);
    write_role(dir, DirRole::STANDBY);
    if (entering && cfg_.debug_role_crash == 2) ::_exit(9);
  };

  // 1. Superblock. A new standby may first fetch a seed from its primary.
  bool both = false;
  std::optional<Superblock> sb = read_superblock(dir, &both);
  if (sb && cfg_.expect_fresh) {
    throw std::runtime_error("a superblock appeared after the restart checks found none; not checked against the "
                             "standby");
  }
  if (sb) require_sb_placement(dir, cfg_.sb_placement_unchecked);
  bool seeded = false;
  if (!sb && !cfg_.seed_from.empty()) {
    bool has_data = !list_streams(dir).empty() || ::access((dir + "/ckpt").c_str(), F_OK) == 0;
    if (has_data) {
      throw std::runtime_error("seed_from: " + dir + " has data but no superblock; clear it first");
    }
    make_dirs(dir);
    enter_standby();
    seed_fetch();
    sb = read_superblock(dir);
    if (!sb) storage_fatal("seed: superblock not readable after seeding");
    seeded = true;
  }
  if (!sb) {
    bool has_data = !list_streams(dir).empty() || ::access((dir + "/ckpt").c_str(), F_OK) == 0;
    if (!cfg_.init || has_data) {
      throw std::runtime_error("no valid SNC superblock in " + dir +
                               (has_data ? " (data present: refusing to initialize, spec C13)"
                                         : " (start with init to create it)"));
    }
    if (supplied) refuse_supplied();
    make_dirs(dir);
    const bool given = cfg_.init_uuid != Uuid{};
    sb = new_superblock(given ? cfg_.init_uuid : random_uuid());
    recovery_.fresh = true;
  }
  if (sb->term > kMaxTerm) throw std::runtime_error("the superblock's term is not a valid one");
  sb_ = *sb;
  list_streams(dir);  // a damaged wal/ is refused before anything is written (AFR-R-38)
  // Else the shards make it side by side, and one may write in it before the other has synced it into the directory.
  if (recovery_.fresh || seeded) make_dirs(dir + "/wal");
  refuse_counter_history(sb_);
  // AD-2: a first block only on both superblock copies, so a lost newest
  // copy cannot hide counter history behind an older one.
  if (!recovery_.fresh && !seeded && sb_.lease_hi == 0 && (entering || !standby_())) refuse_one_copy(dir, both);
  bool rebind_file = false, rebound = false;
  if (cfg_.rebind_old != 0) {
    if (recovery_.fresh) throw std::runtime_error(kNoRebindRecord);  // a leftover file is not this space's
    const u64 was = sb_.lease_authority;
    rebind_file = rebind_authority_(dir);
    rebound = rebind_file || sb_.lease_authority != was;
  }
  // L1-E: the authority a primary's handshake or seed verified here, the
  // only evidence that lets a standby's directory become a primary's.
  u64 verified = 0;
  if (recovery_.fresh) {
    ::unlink((dir + "/lease_authority").c_str());  // not this space's evidence
  }
  const AuthorityRead verified_read = entering ? AuthorityRead::MISSING : read_lease_authority(dir, verified);
  if (verified_read == AuthorityRead::DAMAGED) {
    throw std::runtime_error("damaged lease_authority file in " + dir + ": reseed this directory");
  }
  if (rebind_file) verified = cfg_.rebind_new;
  if (verified_read == AuthorityRead::OK) {
    if (sb_.lease_authority != 0 && sb_.lease_authority != verified) {
      throw std::runtime_error("the lease authority is not the one this directory took blocks from");
    }
    sb_.lease_authority = verified;
  }
  if (standby_() && sb_.lease_authority != 0 && sb_.lease_authority != cfg_.lease_authority) {
    throw std::runtime_error("the lease authority is not the one this directory took blocks from");
  }
  {
    repl::NodeAuthority& na = state_->authority;
    na.id = cfg_.lease_authority;
    na.established = verified_read == AuthorityRead::OK;
    na.establish = [dir, id = na.id] {
      write_lease_authority(dir, id);
      std::fprintf(stderr, "snc: lease authority verified with a peer\n");
    };
  }
  if (!recovery_.fresh) publish_sb_();  // as on disk (a fresh one is published once written)
  std::memcpy(uuid_.data(), sb_.space_uuid, 16);

  // A start that may hold a replica prefix (the directory was last a
  // standby, or its role cannot be read and it has had one) runs the start
  // barrier: the placement read linearizably and adopted before any shard
  // starts (the stored map is not accepted), a re-seal before anything
  // serves, and only then role "primary". Without a control plane to ask
  // (no placement_sync) there are no moves, and nothing to re-seal.
  //
  // Legacy directories (docs/LEGACY_ROLE.md): a superblock from before
  // role files (no kSbRoleTracked) and no role file. Nothing on disk says
  // whether it was a primary's or a standby's (an older standby's
  // directory looks exactly like its primary's), so it never starts as a
  // primary on its own: the operator says which, once (--adopt-role), and
  // even then it starts only through the start barrier. A legacy
  // directory started with --standby has said so already (its role file
  // was written above).
  const bool legacy = !recovery_.fresh && role == DirRole::MISSING && !(sb_.flags & kSbRoleTracked) &&
                      !standby_();
  if (legacy) {
    if (cfg_.adopt_role != Adopt::PRIMARY) {
      throw std::runtime_error(
          "legacy data directory " + dir +
          ": no role file and no role tracking (written by a binary from before role files), so it may hold a "
          "standby's prefix and does not start as a primary. Start it once with --standby [--adopt-role standby] "
          "if it is a standby's, or with --adopt-role primary if it is its group's primary's own disk (checked "
          "against the group's other members, then started through the start barrier)");
    }
    // Refused if what can be seen says otherwise: another member of the
    // group serving or promoting, or one at a newer term of this space.
    if (cfg_.adopt_primary_check) cfg_.adopt_primary_check(uuid_, sb_.term);
    std::fprintf(stderr, "snc: legacy data directory adopted as a primary's; start barrier before serving\n");
  }
  std::optional<Placement> barrier;
  bool after_barrier = false;
  if (!standby_()) {
    after_barrier = role == DirRole::STANDBY || role == DirRole::MALFORMED ||
                    (role == DirRole::MISSING && (sb_.flags & kSbRoleTracked)) || legacy;
    // Blocks of its own do not show it stayed a primary (L1-F), and with or
    // without lease blocks nothing else does (N3). A legacy directory is
    // adopted by the operator, checked by adopt_primary_check.
    if (after_barrier && !legacy && !authority_established_()) {
      throw std::runtime_error("this data directory may hold a standby's records and never verified its lease "
                               "authority with a primary: it does not start as a primary");
    }
    if (!recovery_.fresh && sb_.lease_authority == 0) refuse_held_block(dir, sb_);
    if (after_barrier) {
      std::fprintf(stderr, "snc: data directory role %s: start barrier before serving\n", role_name(role));
      if (cfg_.placement_sync && !cfg_.cluster.empty()) {
        Placement p;
        if (!cfg_.placement_sync(p)) {
          throw std::runtime_error(
              std::string("start barrier: this data directory ") +
              (legacy ? "has no recorded role (a legacy directory may hold a standby's lossy prefix)"
                      : "was last a standby (its records may be a lossy prefix)") +
              ", so the placement must be read linearizably before it serves, and the control plane did not answer");
        }
        if (p.epoch >= cluster_.epoch) {
          ClusterMap m = ClusterMap::assign(cluster_.groups, p.slots, p.epoch);
          m.arrived = p.arrived;
          cluster_ = std::move(m);
        }
        barrier = std::move(p);
      }
    } else if (role == DirRole::MISSING) {
      write_role(dir, DirRole::PRIMARY);  // a new primary's own disk
    }
  }
  // In the superblock written below. Not yet for a legacy directory being
  // adopted as a primary's: until its barrier has written role "primary",
  // a crash must leave it exactly as ambiguous as before (refused again
  // without --adopt-role), not "tracked, role missing".
  // AFR-R-45: a standby's role is written late, so the same holds until then.
  const bool track_after_role = standby_() && !role_written && !(sb_.flags & kSbRoleTracked);
  if (!legacy && !track_after_role) sb_.flags |= kSbRoleTracked;

  // 2. Manifest and type catalog.
  std::optional<Manifest> m;
  if (sb_.active_ckpt != 0) {
    m = read_manifest(dir, sb_.active_ckpt);
    if (!m || std::memcmp(m->space_uuid.data(), uuid_.data(), 16) != 0) {
      storage_fatal("superblock names a checkpoint with no valid manifest");
    }
    for (const auto& t : m->types) {
      const TypeDescriptor* reg = registry().type(t.type_id);
      if (reg == nullptr || reg->schema_ver != t.schema_ver || t.name != reg->name) {
        throw std::runtime_error("type catalog mismatch for type " + std::to_string(t.type_id) +
                                 " (" + t.name + "): refusing to start");
      }
    }
    recovery_.checkpoint_seq = m->seq;
  }

  // 3. Slot map. A cluster member's directory with another shard count than
  // its group's is not remapped to it (checked before anything was written
  // above; here again for a directory just seeded from a peer).
  if (m && m->n_shards != n && !cfg_.cluster.empty()) refuse_cluster_remap(dir, m->n_shards, n);
  if (m && m->n_shards == n) {
    slots_ = m->slots;
  } else {
    if (m && m->slots.epoch == UINT32_MAX) throw std::runtime_error("the shard count of " + dir + " changed too often");
    slots_ = SlotMap::make_default(n, m ? m->slots.epoch + 1 : 1);
    recovery_.remapped = m.has_value();
  }

  // An older binary may have followed its primary across a dropped group.
  History history;
  const HistoryRead history_read = recovery_.fresh ? HistoryRead::MISSING : read_history(dir, history);
  if (standby_() && history_read != HistoryRead::OK) {
    bool empty = !m || (std::all_of(m->parts.begin(), m->parts.end(), [](const auto& p) { return p.objects == 0; }) &&
                        std::all_of(m->start_lsn.begin(), m->start_lsn.end(), [](u64 l) { return l <= 1; }));
    for (u16 s : list_streams(dir)) {
      const u64 from = m && s < m->start_lsn.size() ? m->start_lsn[s] : 1;
      if (empty && scan_stream(dir, s, from, uuid_, [](const WalRecord&, const u8*) {}, cfg_.wal_sync).last_lsn != 0) empty = false;
    }
    if (!empty) {
      throw std::runtime_error("standby data directory " + dir + " holds data but " +
                               (history_read == HistoryRead::MISSING ? "no history file" : "a damaged history file") +
                               " (written before AFR-R-33, or damaged), so it may hold another history than its "
                               "primary's. Reseed it: clear the directory and start with --seed-from");
    }
  }

  // 7 (done early, spec C12): reserve one mint lease per shard before any
  // shard can mint. Every start as a primary takes a fresh block
  // (docs/AFR_LEASE_REUSE.md 7.4); a standby mints nothing until its
  // promotion takes one.
  if (!standby_()) {
    u64 lo = 0, hi = 0;
    sb_.lease_authority = take_lease_block(n, lo, hi);
    sb_.lease_lo = lo;
    sb_.lease_hi = hi;
    sb_.next_lease = lo;
  }
  state_->hooks.lease_base = sb_.next_lease;
  if (!standby_()) sb_.next_lease += n;  // a standby mints nothing: its restarts must not climb into blocks
  ++sb_.generation;
  // AFR-R-45: a standby's replica ports are taken before anything is
  // written, and the role is written only once nothing but the receivers is
  // left to start, so a start that fails in between leaves the role as it was.
  struct Fds {
    std::vector<int> v;
    ~Fds() { for (int f : v) ::close(f); }
  } repl_fds;
  if (standby_()) {
    const u16 base = cfg_.standby_port ? cfg_.standby_port : cfg_.replica_port;
    for (u16 s = 0; s < n; ++s) {
      const int fd = repl::listen_on(cfg_.standby_host, static_cast<u16>(base + s));
      if (fd < 0) {
        const std::string err = std::strerror(errno);
        throw std::runtime_error("standby cannot listen on " + cfg_.standby_host + ":" + std::to_string(base + s) + ": " + err);
      }
      repl_fds.v.push_back(fd);
    }
  }
  if (rebound) {
    // File first, then the superblock (commit below): a crash between leaves a state the rebind finishes.
    if (rebind_file) write_lease_authority(dir, cfg_.rebind_new);
    std::fprintf(stderr, "snc: lease authority rebound to %016llx\n", (unsigned long long)cfg_.rebind_new);
  }
  if (recovery_.fresh) {
    enter_standby();  // nothing here to demote
    Superblock first = sb_;  // AD-2a: both copies from the first start
    --first.generation;
    init_superblock_files(dir, cfg_.sb_placement_unchecked);
    write_superblock(dir, first);
  } else {
    restore_superblock_copies(dir);
  }
  commit_superblock_();
  recovery_.superblock_s = since(t0);

  // D.2 (2.1): the links generation, before any shard can open its links.
  // Missing is fresh only for a directory this process just created or
  // seeded; otherwise it fails closed (no lower incarnation is guessed).
  if (!cfg_.cluster.empty()) open_links_generation_(recovery_.fresh || seeded);

  // 4. Start workers; they hold no WAL until replay finishes.
  rt_->start();
  running_ = true;

  std::vector<u16> streams = list_streams(dir);
  std::vector<u64> taken(streams.size());
  for (std::size_t i = 0; i < streams.size(); ++i) taken[i] = spare_taken_for(dir, streams[i], uuid_);
  for (std::size_t i = 0; i < streams.size(); ++i) {
    if (taken[i] != 0) adopt_spare(dir, streams[i], taken[i]);
  }
  // The manifest decides which streams exist and where each begins (rules E
  // and L, docs/RUST_STAGE2_DESIGN.md): `listed` are replayed, the others only
  // checked against the result and removed.
  std::vector<u16> listed = streams, left;
  if (m) {
    listed.resize(m->start_lsn.size());
    std::iota(listed.begin(), listed.end(), u16{0});
    std::copy_if(streams.begin(), streams.end(), std::back_inserter(left), [&](u16 s) { return s >= listed.size(); });
  }
  std::vector<u64> end_lsn(listed.size(), 0);
  for (u16 s : listed) {
    if (!m) break;
    const std::vector<u64> segs = list_segments(dir, s);
    const u64 start = m->start_lsn[s];
    if (segs.empty()) {
      storage_fatal("WAL stream " + stream_dir(dir, s) + " has no segment, but checkpoint " + std::to_string(m->seq) +
                    " needs it from LSN " + std::to_string(start) + " on: acknowledged records may be lost. A " +
                    "standby whose seeding was cut short is seeded again, from its group's authority");
    }
    if (segs.front() > start) storage_fatal("WAL missing records before " + segment_path(dir, s, segs.front()));
  }
  // The checkpoint was synced only once the log was durable up to all it holds.
  std::vector<u64> image_lsn(listed.size(), 0);
  auto check_reaches = [&](u16 s, const StreamScan& sc) {
    if (!m || !cfg_.wal_sync || seeded) return;
    const u64 reaches = std::max(m->start_lsn[s] - 1, image_lsn[s]);
    if (sc.next_lsn > reaches) return;
    storage_fatal("WAL records missing from LSN " + std::to_string(sc.next_lsn) +
                  ": the checkpoint was taken with the log up to LSN " + std::to_string(reaches) + ": " +
                  stream_dir(dir, s) + ". A standby whose seeding was cut short is seeded again");
  };
  auto load_part = [&](const Manifest::Part& p, const RecordFn& fn) {
    const bool same = scan_part(dir, *m, p, uuid_, [&](const WalRecord& r, const u8* payload) {
      image_lsn[p.stream] = std::max(image_lsn[p.stream], r.lsn);
      fn(r, payload);
    });
    if (!same) storage_fatal("checkpoint part differs from its manifest");
  };
  std::vector<u64> next_lsn(n, 1);
  std::vector<u32> tail_crc(n, 0);  // crc of each stream's last record, for replication
  std::vector<u64> top_hole;  // per stream: the highest LSN of a group recovery dropped
  auto note_holes = [&](u16 s, const StreamScan& sc) {
    if (sc.holes.empty()) return;
    if (top_hole.size() <= s) top_hole.resize(s + 1u, 0);
    top_hole[s] = std::max(top_hole[s], *std::max_element(sc.holes.begin(), sc.holes.end()));
  };
  auto from_lsn = [&](u16 s) -> u64 { return (m && s < m->start_lsn.size()) ? m->start_lsn[s] : 1; };
  // Observability (S0): where a recovery replays each stream from, until
  // the next checkpoint commits (a remap commits one at step 8).
  if (!recovery_.remapped) {
    for (u16 s = 0; s < n; ++s) state_->gauges[s].set_committed_start_lsn(from_lsn(s));
  }

  if (m && !recovery_.remapped) {
    // Same slot map as when the files were written: part s and stream s hold
    // only objects shard s owns, so every shard reads its own files on its
    // own thread and installs directly, all shards in parallel.
    auto own = [&](u16 s) {
      return [this, s](const WalRecord& r, const u8* payload) {
        if (slots_.owner_of(r.id) != s) storage_fatal("record in the wrong shard's stream");
        current_shard()->install(r, payload);
      };
    };
    std::vector<u64> images(n, 0);
    auto t1 = std::chrono::steady_clock::now();
    {
      run_on_all_([&](u16 s) {
        for (const auto& p : m->parts) {
          if (p.stream != s) continue;
          load_part(p, own(s));
          images[s] = p.objects;
        }
      });
    }
    for (u64 i : images) recovery_.images_loaded += i;
    recovery_.checkpoint_load_s = since(t1);

    auto t2 = std::chrono::steady_clock::now();
    std::vector<StreamScan> scans(n);
    run_on_all_([&](u16 s) { scans[s] = scan_stream(dir, s, from_lsn(s), uuid_, own(s), cfg_.wal_sync); });
    for (u16 s = 0; s < n; ++s) {
      recovery_.wal_records_replayed += scans[s].records;
      recovery_.torn_tails += scans[s].torn_tails;
      check_reaches(s, scans[s]);
      note_holes(s, scans[s]);
      next_lsn[s] = std::max(scans[s].last_lsn + 1, from_lsn(s));
      if (scans[s].last_lsn + 1 == next_lsn[s]) tail_crc[s] = scans[s].last_crc;
    }
    recovery_.wal_replay_s = since(t2);
  } else {
    // Shard count changed, or no checkpoint yet (so the slot map the files
    // were written under is unknown): records are read on the control thread
    // and routed to their owners in batches. A remap is followed by a
    // checkpoint before READY (step 8), so this path is rare.
    struct Batch {
      std::vector<u8> bytes;
      u32 count = 0;
    };
    std::vector<Batch> batches(n);
    auto flush_batch = [&](u16 owner) {
      if (batches[owner].count == 0) return;
      auto data = std::make_shared<std::vector<u8>>(std::move(batches[owner].bytes));
      batches[owner] = Batch{};
      submit_(owner, [data] {
        Shard* s = current_shard();
        std::size_t off = 0;
        while (off < data->size()) {
          WalRecord r;
          std::memcpy(&r, data->data() + off, sizeof(r));
          s->install(r, data->data() + off + sizeof(r));
          off += r.total_len;
        }
      });
    };
    auto route = [&](const WalRecord& r, const u8* payload) {
      u16 owner = slots_.owner_of(r.id);
      Batch& b = batches[owner];
      std::size_t at = b.bytes.size();
      b.bytes.resize(at + r.total_len);
      std::memcpy(b.bytes.data() + at, &r, sizeof(r));
      std::memcpy(b.bytes.data() + at + sizeof(r), payload, r.total_len - sizeof(r));
      if (++b.count >= 4096) flush_batch(owner);
    };
    auto barrier = [&] {
      for (u16 s = 0; s < n; ++s) flush_batch(s);
      run_on_all_([](u16) {});  // submit queues are FIFO: everything before is installed
    };

    auto t1 = std::chrono::steady_clock::now();
    if (m) {
      for (const auto& p : m->parts) {
        load_part(p, route);
        recovery_.images_loaded += p.objects;
      }
    }
    barrier();
    recovery_.checkpoint_load_s = since(t1);

    auto t2 = std::chrono::steady_clock::now();
    for (u16 s : listed) {
      StreamScan sc = scan_stream(dir, s, from_lsn(s), uuid_, route, cfg_.wal_sync);
      check_reaches(s, sc);
      if (m) end_lsn[s] = sc.next_lsn;
      recovery_.wal_records_replayed += sc.records;
      recovery_.torn_tails += sc.torn_tails;
      note_holes(s, sc);
      if (s < n) {
        next_lsn[s] = std::max(sc.last_lsn + 1, from_lsn(s));
        if (sc.last_lsn + 1 == next_lsn[s]) tail_crc[s] = sc.last_crc;
      }
    }
    barrier();
    recovery_.wal_replay_s = since(t2);
  }
  check_leftovers_(left);
  for (u16 s : left) remove_stream(dir, s);
  // An object may have come from a stream that goes now, and its later records
  // are elsewhere. The check above could not tell a record from before that,
  // should the removal after the checkpoint be cut short.
  for (u16 s = n; m && s < listed.size(); ++s) remove_covered(dir, s, m->start_lsn[s], end_lsn[s], uuid_);

  // Durable before any WAL write, link or client op (AFR-R-33 PO-4).
  bool forked = false;
  if (!dir.empty()) {
    const std::optional<History> h =
        open_history(dir, history_read, history, standby_(), recovery_.fresh, recovery_.remapped, top_hole, next_lsn,
                     forked);
    repl::NodeHistory& nh = state_->history;
    if (h) {
      nh.id = h->id;
      nh.known = true;
    }
    nh.adopt = [this, dir](const Uuid& id) {
      History a;
      a.id = id;
      write_history(dir, a);
      std::fprintf(stderr, "snc: standby with no WAL adopted its primary's history\n");
    };
  }

  if (cfg_.restart_check && !standby_() && !cfg_.replica_host.empty()) {
    std::vector<Config::RestartShard> seen(n);
    for (u16 s = 0; s < n; ++s) {
      Config::RestartShard& r = seen[s];
      r.next_lsn = next_lsn[s];
      repl::HelloAck a{};
      const Shard::ReplicaConfig rc = replica_config(cfg_, slots_, uuid_, sb_.term, s, false, &degrade_ok_,
                                                     &record_, process_cpus_, &state_->history,
                                                     &state_->authority);
      r.answered = repl::probe_standby(rc.sender, static_cast<int>(cfg_.restart_probe_ms), a);
      if (!r.answered) continue;
      r.status = a.status;
      r.standby_next = a.next_lsn;
      r.standby_crc = a.last_crc;
      if (a.status == 0 && a.next_lsn > 1 && a.next_lsn <= next_lsn[s]) {
        read_stream_range(dir, s, a.next_lsn - 1, a.next_lsn, uuid_, [&](const u8* rec, u32) {
          std::memcpy(&r.local_crc, rec, 4);  // WalRecord::crc32c
          r.local_known = true;
          return false;
        });
      }
    }
    cfg_.restart_check(seen);
  }

  // 6. Index rebuild and new WAL segments (never append to a possibly torn one).
  auto t3 = std::chrono::steady_clock::now();
  WalConfig wc;
  wc.data_dir = dir;
  wc.uuid = uuid_;
  wc.segment_bytes = cfg_.wal_segment_bytes;
  wc.group_commit_us = cfg_.group_commit_us;
  wc.sync = cfg_.wal_sync;
  wc.direct = cfg_.wal_direct;
  spares_ = std::make_unique<SegmentPreparer>(dir, n, cfg_.wal_segment_bytes, cfg_.wal_direct);
  wc.spares = spares_.get();

  // An ID replayed here inside the fresh block: the authority handed out a
  // block this directory already holds IDs from.
  {
    std::atomic<u64> max_seen{0};
    run_on_all_([&](u16) {
      u64 m = current_shard()->max_lease_seen();
      u64 cur = max_seen.load();
      while (m > cur && !max_seen.compare_exchange_weak(cur, m)) {}
    });
    if (max_seen.load() >= state_->hooks.lease_base && !standby_()) {
      throw std::runtime_error("an ID in this directory is in the fresh lease block");
    }
  }

  enter_standby();
  if (track_after_role) {
    sb_.flags |= kSbRoleTracked;
    ++sb_.generation;
    commit_superblock_();
  }
  // Grants are not kept across a restart: one given before it may still
  // be live (docs/AFR_PRIMARY_LEASE_DESIGN.md 5.3). Waited out before the
  // standby link starts, so the wait does not count against its timeout.
  if (!cfg_.replica_host.empty() || standby_() || cfg_.replica_degrade_gated || after_barrier) {
    run_on_all_([&](u16) { current_shard()->set_grant_until(start_ns_ + repl::kLeaseNs); });
    if (!standby_()) wait_for_lease(start_ns_ + repl::kLeaseNs);
  }
  if (!cfg_.replica_host.empty() || standby_()) {
    state_->unproven = n;
    run_on_all_([&](u16 s) {
      Shard::ReplicaConfig rc = replica_config(cfg_, slots_, uuid_, sb_.term, s, standby_(), &degrade_ok_, &record_, process_cpus_, &state_->history, &state_->authority);
      rc.unproven = &state_->unproven;
      rc.receiver.node_term = &state_->node_term;
      if (s < repl_fds.v.size()) rc.receiver.listen_fd = std::exchange(repl_fds.v[s], -1);
      current_shard()->set_replication(rc);
    });
  }
  run_on_all_([&](u16 s) {
    if (tail_crc[s] != 0) current_shard()->set_wal_tail(next_lsn[s] - 1, tail_crc[s]);
    if (barrier) reseal_from(*barrier);
    current_shard()->finish_recovery(wc, next_lsn[s]);
  });
  recovery_.index_rebuild_s = since(t3);
  if (after_barrier) {
    finish_barrier(barrier.has_value());
    if (!(sb_.flags & kSbRoleTracked)) {  // an adopted legacy primary: role "primary" is on disk now
      sb_.flags |= kSbRoleTracked;
      ++sb_.generation;
      commit_superblock_();
    }
  }

  // 8. A changed slot map needs a checkpoint before READY (spec C9) so no
  // object's history spans two streams, and so does a space without one:
  // nothing else shows which streams it has.
  // A dropped group above the checkpoint start (a fork, or one already
  // recorded by a crash before this checkpoint): so no seed needs WAL across it.
  // And a seeded standby replaces the seed, whose images are of LSNs that its
  // own log does not have yet.
  bool hole_above_ckpt = false;
  for (u16 s = 0; s < std::min<std::size_t>(n, top_hole.size()); ++s) hole_above_ckpt |= top_hole[s] >= from_lsn(s);
  if (recovery_.remapped || !m || hole_above_ckpt || seeded) {
    auto t4 = std::chrono::steady_clock::now();
    checkpoint();
    recovery_.final_checkpoint_s = since(t4);
  }
  for (u16 s = 0; s < n; ++s) recovery_.objects += stats(s).objects;
  recovery_.total_s = since(t0);

  seed_ = std::make_unique<Seeding>();
  seed_->history = &state_->history;
  seed_->wal_pin.assign(n, 0);
  if (cfg_.seed_port != 0) {
    int fd = ::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
    int one = 1;
    ::setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(cfg_.seed_port);
    if (::inet_pton(AF_INET, cfg_.listen_host.c_str(), &a.sin_addr) != 1 ||
        ::bind(fd, reinterpret_cast<sockaddr*>(&a), sizeof(a)) != 0 || ::listen(fd, 4) != 0) {
      ::close(fd);
      throw std::runtime_error("cannot listen for seeds on " + cfg_.listen_host + ":" +
                               std::to_string(cfg_.seed_port));
    }
    seed_->listen_fd = fd;
    seed_->thread = std::thread([this] { serve_seed(); });
  }
}

// Rule L (docs/RUST_STAGE2_DESIGN.md): the streams the checkpoint does not
// name. Its writer had read all of them, or they never held anything, so the
// last record of each object must agree with what was recovered. Nothing is
// removed before all of them have passed.
void Engine::check_leftovers_(const std::vector<u16>& left) {
  struct Last {
    WalRecord r;
    u16 stream;
  };
  std::map<ObjectID, Last> last;
  for (u16 s : left) {
    const std::vector<u64> segs = list_segments(cfg_.data_dir, s);  // what came before the first is removed
    scan_stream(cfg_.data_dir, s, segs.empty() ? 1 : segs.front(), uuid_, [&](const WalRecord& r, const u8*) {
      Last& l = last[r.id];
      if (l.r.version < r.version) l = {r, s};
    }, cfg_.wal_sync);
  }
  if (last.empty()) return;
  run_on_all_([&](u16 shard) {
    for (const auto& [id, l] : last) {
      if (slots_.owner_of(id) != shard || current_shard()->agrees(l.r)) continue;
      storage_fatal("WAL stream " + stream_dir(cfg_.data_dir, l.stream) + " is not one of the checkpoint's, and its " +
                    "last record of " + id.to_string() + " (version " + std::to_string(l.r.version) +
                    ") does not agree with it: nothing was removed");
    }
  });
}

// The move states in which the start barrier seals the slot at its source:
// SEALED and STAGED (the seal must still hold), and PREPARED: the driver
// seals next (the same record; SEAL is idempotent for a move), and a
// starting node that the commit gate cannot see yet (an offline start has
// no admin port, so no ROLE m) must not serve a slot a move may be about
// to take (review of the slice, finding 3). An abort unseals it as usual.
static bool barrier_seals(PlacementMove::State s) {
  return s == PlacementMove::State::PREPARED || s == PlacementMove::State::SEALED ||
         s == PlacementMove::State::STAGED;
}

// On a shard's thread: the start barrier's re-seal, if `p` says this group
// is moving a slot away (PREPARED, SEALED or STAGED) and this shard owns it.
void Engine::reseal_from(const Placement& p) {
  const PlacementMove& m = p.move;
  if (barrier_seals(m.state) &&
      m.from == cfg_.group_id) {
    current_shard()->set_reseal(m.slot, m.id, m.to, m.epoch);
  }
}

// The end of the start barrier: every re-seal durable here, then (with a
// control plane) the placement read once more, in case the move went on
// while this node recovered, and only then role "primary".
void Engine::finish_barrier(bool synced) {
  const u16 n = cfg_.runtime.n_shards;
  auto wait_local = [&](u16 s, u64 lsn) {
    while (!on_shard(s, [&] { return current_shard()->lsn_local_durable(lsn); })) {
      std::this_thread::sleep_for(std::chrono::microseconds(200));
    }
  };
  for (u16 s = 0; s < n; ++s) wait_local(s, on_shard(s, [] { return current_shard()->reseal_lsn(); }));
  if (synced) {
    Placement p;
    if (!cfg_.placement_sync(p)) {
      throw std::runtime_error("start barrier: the control plane stopped answering before this node could serve");
    }
    update_placement(p.slots, p.epoch, &p.arrived);
    const PlacementMove& m = p.move;
    if (barrier_seals(m.state) &&
        m.from == cfg_.group_id) {
      const u16 s = slots_.owner[m.slot];
      const u64 lsn = on_shard(s, [&] {
        u64 l = 0;
        current_shard()->reseal_slot(m.slot, m.id, m.to, m.epoch, l);
        return l;
      });
      wait_local(s, lsn);
    }
  }
  if (cfg_.debug_barrier_hold_ms) {
    std::fprintf(stderr, "debug: start barrier held %u ms before role primary\n", cfg_.debug_barrier_hold_ms);
    std::this_thread::sleep_for(std::chrono::milliseconds(cfg_.debug_barrier_hold_ms));
  }
  if (cfg_.debug_barrier_crash) {
    std::fprintf(stderr, "debug: crash before role primary\n");
    std::fflush(stderr);
    ::_exit(9);
  }
  write_role(cfg_.data_dir, DirRole::PRIMARY);
  std::fprintf(stderr, "snc: start barrier done: serving as a primary\n");
}

void Engine::wait_for_lease(u64 until) {
  for (u64 now; (now = repl::lease_now()) < until;) {
    std::this_thread::sleep_for(std::chrono::nanoseconds(until - now));
  }
}

bool Engine::authority_established_() {
  std::lock_guard<std::mutex> g(state_->authority.mu);
  return state_->authority.established;
}

double Engine::promote(u64 term) {
  Op op(*this);
  if (!op) throw std::logic_error("promote: not a running standby");
  g_debug_promote_at_control.store(true);  // tests only (C1A): waiting for the lock until it clears
  // Durable control (section 10): the whole promotion, so a checkpoint
  // runs wholly before it (as a standby) or wholly after (as the primary).
  std::lock_guard<std::mutex> control(control_mu_);
  g_debug_promote_at_control.store(false);
  if (!running_ || !standby_() || cfg_.data_dir.empty()) {
    throw std::logic_error("promote: not a running standby");
  }
  if (term > kMaxTerm || term != sb_.term + 1) {
    throw std::runtime_error("promote: term " + std::to_string(term) + " is not the one after this node's, " +
                             std::to_string(sb_.term));
  }
  refuse_counter_history(sb_);
  {
    bool both = false;
    (void)read_superblock(cfg_.data_dir, &both);
    refuse_one_copy(cfg_.data_dir, both);
  }
  const auto t0 = std::chrono::steady_clock::now();
  const u16 n = cfg_.runtime.n_shards;
  // The start barrier (docs/MIGRATION_FAIL_CLOSED.md 5a), first: this
  // standby's prefix may be lossy, so it serves nothing before it has read
  // the placement linearizably. If it cannot, nothing has changed.
  std::optional<Placement> barrier;
  if (cfg_.placement_sync && !cfg_.cluster.empty()) {
    Placement p;
    if (!cfg_.placement_sync(p)) {
      throw std::runtime_error("promote: no linearizable placement read (start barrier)");
    }
    barrier = std::move(p);
  }
  if (!authority_established_()) {
    throw std::runtime_error("promote: this standby never verified its lease authority with a primary "
                             "(no handshake or seed): not promoted");
  }
  // 0. A fresh lease block first: without one, nothing has changed yet.
  u64 block_lo = 0, block_hi = 0;
  const u64 authority = take_lease_block(n, block_lo, block_hi);
  // The synced map, adopted (a commit that already happened makes the
  // slot foreign here; its arrival decides the proof).
  if (barrier) update_placement(barrier->slots, barrier->epoch, &barrier->arrived);
  // 1. Take no more records, and wait until all installed are durable: the
  // follow-ups resumed below act on them.
  // The listeners stay, refusing the old primary's term.
  run_on_all_([&](u16) { current_shard()->stop_standby(term); });
  while (true) {
    std::atomic<bool> settled{true};
    run_on_all_([&](u16) {
      if (!current_shard()->standby_settled()) settled = false;
    });
    if (settled) break;
    std::this_thread::sleep_for(std::chrono::microseconds(200));
  }
  // No ping is taken any more: serve nothing before every grant given ends.
  {
    std::atomic<u64> grant{0};
    run_on_all_([&](u16) {
      const u64 g = current_shard()->grant_until();
      u64 cur = grant.load();
      while (g > cur && !grant.compare_exchange_weak(cur, g)) {}
    });
    wait_for_lease(grant.load());
  }
  {
    repl::NodeHistory& nh = state_->history;
    std::lock_guard<std::mutex> g(nh.mu);
    if (!nh.known) {
      nh.id = random_uuid();
      write_history(cfg_.data_dir, History{nh.id, {}});
      nh.known = true;
    }
  }
  // 2. The new term, and leases above every ID the old primary minted,
  // durable before anything is served.
  std::atomic<u64> max_seen{0};
  run_on_all_([&](u16) {
    u64 m = current_shard()->max_lease_seen();
    u64 cur = max_seen.load();
    while (m > cur && !max_seen.compare_exchange_weak(cur, m)) {}
  });
  if (max_seen.load() >= block_lo) throw std::runtime_error("promote: a replicated ID is in the fresh lease block");
  const u64 base = block_lo;
  {
    std::unique_lock<std::mutex> g;
    if (seed_) g = std::unique_lock<std::mutex>(seed_->mu);
    sb_.lease_authority = authority;
    sb_.lease_lo = block_lo;
    sb_.lease_hi = block_hi;
    sb_.next_lease = base + n;
    sb_.term = term;
    ++sb_.generation;
    commit_superblock_();
  }
  if (g_debug_park_promote.load()) {  // tests only (S3.3 C2-C4)
    g_debug_promote_parked.store(true);
    while (g_debug_park_promote.load()) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    g_debug_promote_parked.store(false);
  }
  // 3. Serve. Follow-ups wait until every shard is a primary (as after
  // recovery): one sent to a shard still a standby would run outside its log.
  serving_since_ns_ = boot_ns();
  role_.store(Role::PRIMARY);  // under control_mu_: no checkpoint sees a mix
  state_->unproven = cfg_.runtime.n_shards;
  run_on_all_([&](u16 s) {
    Shard* sh = current_shard();
    sh->pause_emits(true);
    sh->set_lease(base + s);
    if (barrier) reseal_from(*barrier);
    Shard::ReplicaConfig rc = replica_config(cfg_, slots_, uuid_, sb_.term, s, false, &degrade_ok_, &record_, process_cpus_, &state_->history, &state_->authority);
    rc.unproven = &state_->unproven;
    sh->promote(rc, cfg_.data_dir);
  });
  release_emits();
  finish_barrier(false);  // the re-seal durable here, then role "primary"
  return std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
}

CheckpointReport Engine::checkpoint() {
  CheckpointReport rep;
  // The permit is held to the end: stop() waits for it. Not running
  // (constructed, stopping, stopped): nothing is started, seq 0.
  Op op(*this);
  if (!op) return rep;
  // Durable control (section 10): one checkpoint at a time, and never
  // overlapping a promotion. Its role view is fixed for its whole run.
  std::lock_guard<std::mutex> control(control_mu_);
  if (cfg_.data_dir.empty() || !running_) return rep;
  rep.standby = standby_();
  const auto t0 = std::chrono::steady_clock::now();
  const std::string& dir = cfg_.data_dir;
  const u16 n = cfg_.runtime.n_shards;
  u64 seq = sb_.active_ckpt + 1;
  rep.seq = seq;
  // Observability (S0): the node's phase, read by HEALTH without waiting.
  NodeCkptGauges& ng = state_->node_ckpt;
  const u64 g0 = sri_now_ns();
  ng.seq.store(seq, std::memory_order_relaxed);
  ng.started_ns.store(g0, std::memory_order_relaxed);
  ng.phase.store(static_cast<u64>(NodeCkptPhase::SHARDS), std::memory_order_relaxed);
  make_dirs(ckpt_dir(dir, seq));

  // Expired client sessions go first (a standby gets the deletes from its
  // primary).
  if (cfg_.session_ttl_s != 0 && !standby_() && serving_since_ns_ != 0 &&
      boot_ns() >= serving_since_ns_ + cfg_.session_ttl_s * 1'000'000'000ull) {
    const u32 now_s = static_cast<u32>(::time(nullptr));
    run_on_all_([&](u16) { current_shard()->expire_sessions(now_s, cfg_.session_ttl_s); });
  }

  // Steps 1 to 3: every shard writes and syncs its part.
  std::vector<Shard::CheckpointResult> results(n);
  std::latch done(n);
  for (u16 s = 0; s < n; ++s) {
    submit_(s, [&, s] {
      current_shard()->begin_checkpoint(dir, uuid_, seq, [&, s](const Shard::CheckpointResult& r) {
        results[s] = r;
        done.count_down();
      });
    });
  }
  done.wait();
  // Tests only (S3 T7): every part is written and synced; nothing names
  // this checkpoint yet. A crash here must recover from the previous one.
  if (g_debug_ckpt_hold_commit.load()) {
    g_debug_ckpt_commit_reached.store(true);
    while (g_debug_ckpt_hold_commit.load()) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    g_debug_ckpt_commit_reached.store(false);
  }
  const u64 g1 = sri_now_ns();
  ng.phase.store(static_cast<u64>(NodeCkptPhase::COMMIT), std::memory_order_relaxed);
  fsync_dir(ckpt_dir(dir, seq));

  // Step 4: manifest, then the superblock switch (spec C6).
  Manifest m;
  m.seq = seq;
  m.space_uuid = uuid_;
  m.n_shards = n;
  m.slots = slots_;
  m.start_lsn.resize(n);
  for (u16 s = 0; s < n; ++s) {
    m.start_lsn[s] = results[s].start_lsn;
    m.parts.push_back(Manifest::Part{s, results[s].objects, results[s].bytes, results[s].digest});
    rep.objects += results[s].objects;
    rep.bytes += results[s].bytes;
  }
  for (const auto& t : registry().types()) m.types.push_back({t.type_id, t.schema_ver, t.name});
  write_manifest(dir, m);
  // Tests only (S4-T5): the manifest names this checkpoint, the superblock
  // does not yet. A crash here must recover from the previous one.
  if (g_debug_ckpt_hold_sb.load()) {
    g_debug_ckpt_sb_reached.store(true);
    while (g_debug_ckpt_hold_sb.load()) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    g_debug_ckpt_sb_reached.store(false);
  }
  // Replication: the first LSN each shard's standby may still need, and
  // seeds in progress (docs/REPLICATION.md). WAL from there is kept.
  std::vector<u64> keep_from(n, 0), link_acked(n, 0);
  run_on_all_([&](u16 s) {
    keep_from[s] = current_shard()->repl_retain_from();
    link_acked[s] = current_shard()->repl_link_acked();
  });
  std::unique_lock<std::mutex> seed_lock;
  if (seed_) {
    seed_lock = std::unique_lock<std::mutex>(seed_->mu);
    const bool expired = std::chrono::steady_clock::now() > seed_->wal_pin_until;
    for (u16 s = 0; s < n; ++s) {
      u64& pin = seed_->wal_pin[s];
      // Released once the standby linked now is past it.
      if (pin != 0 && (expired || link_acked[s] >= pin)) pin = 0;
      if (pin != 0 && (keep_from[s] == 0 || pin < keep_from[s])) keep_from[s] = pin;
    }
  }
  u64 old = sb_.active_ckpt;
  sb_.active_ckpt = seq;
  // A standby has installed IDs minted under its primary's leases; once the
  // checkpoint drops their records, only the superblock remembers them.
  {
    std::atomic<u64> max_seen{0};
    run_on_all_([&](u16) {
      u64 m = current_shard()->max_lease_seen();
      u64 cur = max_seen.load();
      while (m > cur && !max_seen.compare_exchange_weak(cur, m)) {}
    });
    if (sb_.lease_hi == 0 || standby_()) sb_.next_lease = std::max(sb_.next_lease, max_seen.load() + 1);
  }
  ++sb_.generation;
  rep.term = sb_.term;
  commit_superblock_();
  // Committed: a recovery now replays each stream from its start LSN.
  for (u16 s = 0; s < n; ++s) state_->gauges[s].set_committed_start_lsn(m.start_lsn[s]);
  const u64 g2 = sri_now_ns();
  ng.phase.store(static_cast<u64>(NodeCkptPhase::RECLAIM), std::memory_order_relaxed);

  // Step 5: only now delete what the new checkpoint covers (spec C10),
  // except a checkpoint a seed is still sending.
  if (old != 0) {
    if (seed_ && seed_->ckpt_pins.count(old)) seed_->deferred.push_back(old);
    else remove_tree(ckpt_dir(dir, old));
  }
  if (seed_lock.owns_lock()) seed_lock.unlock();
  for (u16 s : list_streams(dir)) {
    if (s >= n) {
      remove_stream(dir, s);
      ++rep.segments_deleted;
      continue;
    }
    std::vector<u64> segs = list_segments(dir, s);
    // Segments the checkpoint covers but a standby may still need, kept up
    // to a budget; beyond it the oldest go and that standby needs a seed.
    u64 keep = m.start_lsn[s];
    if (keep_from[s] != 0) keep = std::min(keep, keep_from[s]);
    std::size_t held = 0;
    for (std::size_t i = 0; i + 1 < segs.size(); ++i) {
      if (segs[i + 1] <= m.start_lsn[s] && segs[i + 1] > keep) ++held;
    }
    const std::size_t budget =
        static_cast<std::size_t>(cfg_.replica_retain_disk_bytes / cfg_.wal_segment_bytes);
    for (std::size_t i = 0; i + 1 < segs.size(); ++i) {
      // Segment i holds LSNs below segs[i+1]; drop it if all are below start_lsn.
      if (segs[i + 1] > m.start_lsn[s]) continue;
      bool needed = segs[i + 1] > keep;
      if (needed && held > budget) {
        needed = false;
        --held;
      }
      // Only a real segment i+1 ends segment i: a stray file under a segment
      // name must not get live records deleted (AFR-R-48).
      if (!needed && segment_header_ok(dir, s, segs[i + 1], uuid_)) {
        ::unlink(segment_path(dir, s, segs[i]).c_str());
        ++rep.segments_deleted;
      }
    }
    fsync_dir(stream_dir(dir, s));
  }
  fsync_dir(dir + "/ckpt");
  fsync_dir(dir + "/wal");
  rep.seconds = since(t0);
  const u64 g3 = sri_now_ns();
  ng.last_shards_us.store((g1 - g0) / 1000, std::memory_order_relaxed);
  ng.last_commit_us.store((g2 - g1) / 1000, std::memory_order_relaxed);
  ng.last_reclaim_us.store((g3 - g2) / 1000, std::memory_order_relaxed);
  ng.last_total_us.store((g3 - g0) / 1000, std::memory_order_relaxed);
  ng.completed.fetch_add(1, std::memory_order_relaxed);
  ng.started_ns.store(0, std::memory_order_relaxed);
  ng.phase.store(static_cast<u64>(NodeCkptPhase::IDLE), std::memory_order_relaxed);
  return rep;
}

// ---- Slot moves (docs/MIGRATION.md) ------------------------------------------------

template <class F>
auto Engine::on_shard(u16 shard, F fn) -> decltype(fn()) {
  using R = decltype(fn());
  require_op();
  std::optional<R> out;
  std::latch done(1);
  submit_(shard, [&] {
    out.emplace(fn());
    done.count_down();
  });
  done.wait();
  return std::move(*out);
}

template <typename F>
void Engine::on_shard_steps(u16 shard, F step) {
  std::latch back(1);
  require_op();  // the caller's permit covers the whole chain
  std::function<void()> task = [&] {
    if (step()) {
      back.count_down();  // the last touch of this frame
      return;
    }
    rt_->submit(shard, task);  // on the shard thread: the caller's permit still holds
  };
  rt_->submit(shard, task);
  back.wait();
}

bool Engine::update_placement(const std::array<u8, kSlots>& slots, u64 epoch,
                              const std::array<SlotArrival, kSlots>* arrived) {
  Op op(*this);
  if (!op || !running_ || cfg_.cluster.empty()) return false;
  std::lock_guard<std::mutex> g(map_mu_);
  const ClusterMap* cur = map_.load();
  // Epoch only: arrivals change with an epoch (a commit, or the backfill,
  // which raises it so nodes adopt it).
  if (epoch <= cur->epoch) return false;
  auto next = std::make_unique<ClusterMap>(ClusterMap::assign(cur->groups, slots, epoch));
  if (arrived) next->arrived = *arrived;
  const ClusterMap* p = next.get();
  maps_.push_back(std::move(next));
  map_.store(p);
  std::fprintf(stderr, "snc: placement epoch %llu adopted (was %llu)\n", (unsigned long long)epoch,
               (unsigned long long)cur->epoch);
  run_on_all_([&](u16) { current_shard()->set_map(p); });
  run_on_all_([&](u16) { current_shard()->map_changed(); });
  return true;
}

u64 Engine::epoch_seen() const {
  const u64 h = state_ ? state_->epoch_hint.load() : 0;
  return h > map_.load()->epoch ? h : 0;
}

// Asks the control plane every placement_poll_ms, and at once when a node
// link shows a newer epoch: invariant 14, the hot path only reads the map
// it caches; this thread is what refreshes it.
void Engine::watch_placement() {
  using clock = std::chrono::steady_clock;
  auto last = clock::now() - std::chrono::hours(1);
  while (!watcher_stop_) {
    std::this_thread::sleep_for(std::chrono::milliseconds(10));
    const auto since_last = clock::now() - last;
    const bool due = since_last >= std::chrono::milliseconds(cfg_.placement_poll_ms);
    const bool hinted = epoch_seen() != 0 && since_last >= std::chrono::milliseconds(50);
    if (!due && !hinted) continue;
    last = clock::now();
    refresh_placement();
  }
}

bool Engine::refresh_placement() {
  if (!cfg_.placement_fetch) return false;
  Placement p;
  return cfg_.placement_fetch(p) && update_placement(p.slots, p.epoch, &p.arrived);
}

Status Engine::wait_lsn(u16 shard, u64 lsn, double timeout_s) {
  const auto t0 = std::chrono::steady_clock::now();
  while (true) {
    const int r = on_shard(shard, [&] {
      Shard* s = current_shard();
      if (s->withdrawn()) return 2;
      return s->lsn_durable(lsn) ? 1 : 0;
    });
    if (r == 1) return Status::OK;
    if (r == 2) return Status::E_FENCED;  // will never be acknowledged here
    if (since(t0) > timeout_s) return Status::E_OVERLOADED;
    std::this_thread::sleep_for(std::chrono::milliseconds(1));
  }
}

SlotReport Engine::slot_report(u16 slot) {
  Op op(*this);
  if (!op || !running_) return SlotReport{};
  SlotReport r = on_shard(slots_.owner[slot], [&] { return current_shard()->slot_report(slot); });
  r.authority = lineage();
  return r;
}

std::vector<SlotReport> Engine::slot_states() {
  std::vector<SlotReport> out;
  Op op(*this);
  if (!op || !running_) return out;
  std::mutex mu;
  run_on_all_([&](u16) {
    std::vector<SlotReport> v;
    current_shard()->slot_states(v);
    std::lock_guard<std::mutex> g(mu);
    out.insert(out.end(), v.begin(), v.end());
  });
  std::sort(out.begin(), out.end(), [](const SlotReport& a, const SlotReport& b) { return a.slot < b.slot; });
  return out;
}

// N4: both sides of a move on one lease lineage, each checking before it writes.
static bool same_lineage(u64 own, u64 peer) { return own != 0 && own == peer; }

// N4b: only IDs minted from lease blocks move.
static bool block_minted(const std::vector<SlotObject>& objs) {
  for (const SlotObject& o : objs) {
    if (o.id.lease() < kFirstBlockLease) return false;
  }
  return true;
}

Status Engine::seal_slot(u16 slot, u64 move, u16 to, u64 epoch, u64 peer, SlotReport& out, double timeout_s) {
  Op op(*this);
  if (!op) return Status::E_SHUTTING_DOWN;
  if (!same_lineage(lineage(), peer)) {
    out = slot_report(slot);
    return Status::E_LINEAGE;
  }
  const u16 sh = slots_.owner[slot];
  u64 lsn = 0;
  const u64 t0 = trace::enabled() ? trace::now_ns() : 0;
  Status st = on_shard(sh, [&] { return current_shard()->seal_slot(slot, move, to, epoch, lsn); });
  const u64 t1 = trace::enabled() ? trace::now_ns() : 0;
  if (st == Status::OK) st = wait_lsn(sh, lsn, timeout_s);
  SNC_TRACE("seal slot=%u move=%llx on_shard_ms=%.1f wait_lsn_ms=%.1f status=%s", slot, (unsigned long long)move,
            (t1 - t0) / 1e6, trace::enabled() ? (trace::now_ns() - t1) / 1e6 : 0.0, status_name(st));
  out = slot_report(slot);
  return st;
}

Status Engine::unseal_slot(u16 slot, u64 move, SlotReport& out, double timeout_s) {
  Op op(*this);
  if (!op) return Status::E_SHUTTING_DOWN;
  const u16 sh = slots_.owner[slot];
  u64 lsn = 0;
  Status st = on_shard(sh, [&] { return current_shard()->unseal_slot(slot, move, lsn); });
  if (st == Status::OK) st = wait_lsn(sh, lsn, timeout_s);
  out = slot_report(slot);
  return st;
}

Status Engine::export_slot(u16 slot, u64 move, bool final, const std::vector<SlotObject>& have,
                           std::vector<SlotObject>& out, u64& count, u64& digest) {
  Op op(*this);
  if (!op) return Status::E_SHUTTING_DOWN;
  if (lineage() == 0) return Status::E_LINEAGE;
  const u16 sh = slots_.owner[slot];
  if (final) {
    // The seal is durable before its state is shown to anyone.
    const SlotReport r = slot_report(slot);
    if (r.phase == static_cast<u8>(SlotPhase::SEALED) && r.move_id == move && !r.durable) {
      u64 lsn = 0;
      on_shard(sh, [&] { return current_shard()->seal_slot(slot, move, r.group, r.epoch, lsn); });
      if (const Status w = wait_lsn(sh, lsn, 10); w != Status::OK) return w;
    }
  }
  const u64 t0 = trace::enabled() ? trace::now_ns() : 0;
  const Status st =
      on_shard(sh, [&] { return current_shard()->export_slot(slot, move, final, have, out, count, digest); });
  SNC_TRACE("export slot=%u move=%llx final=%d have=%zu out=%zu on_shard_ms=%.1f status=%s", slot,
            (unsigned long long)move, final ? 1 : 0, have.size(), out.size(),
            trace::enabled() ? (trace::now_ns() - t0) / 1e6 : 0.0, status_name(st));
  return st;
}

Status Engine::slot_objects(u16 slot, std::vector<SlotObject>& out) {
  Op op(*this);
  if (!op) return Status::E_SHUTTING_DOWN;
  on_shard(slots_.owner[slot], [&] {
    current_shard()->slot_objects(slot, false, out);
    return 0;
  });
  return Status::OK;
}

// S1 (docs/MIGRATION_STAGING.md 3.2): the request runs as a chain of
// shard tasks driven from this (control) thread; between two units the
// shard runs whatever else is queued. Every exit releases the chain's
// registration. The chain is volatile: what it wrote is ordinary staged
// records, inert in a foreign slot, found again by a retry's HAVE.
Status Engine::stage_slot(u16 slot, u64 move, u16 from, u64 epoch, u64 peer, bool final,
                          const std::vector<SlotObject>& objs, u64 count, u64 digest, SlotReport& out,
                          double timeout_s) {
  Op op(*this);
  if (!op) return Status::E_SHUTTING_DOWN;
  if (!same_lineage(lineage(), peer) || !block_minted(objs)) {
    out = slot_report(slot);
    return Status::E_LINEAGE;
  }
  const u16 sh = slots_.owner[slot];
  StageChain c;
  c.slot = slot;
  c.move = move;
  c.from = from;
  c.epoch = epoch;
  c.final = final;
  c.objs = &objs;
  c.count = count;
  c.digest = digest;
  // Sized here, off the shard: growing it entry by entry would rehash
  // inside a unit.
  if (final) c.listed.reserve(objs.size());
  if (cfg_.move_units) {
    c.unit_ns = u64{cfg_.move_unit_us} * 1000;
    c.unit_bytes = cfg_.move_unit_bytes;
    c.window_bytes = cfg_.move_window_bytes;
  }
  const u64 t0 = trace::now_ns();
  SNC_TRACE("stage_begin slot=%u move=%llx final=%d objs=%zu shard=%u", slot, (unsigned long long)move, final ? 1 : 0,
            objs.size(), sh);
  Status st;
  u64 window_waits = 0;
  if (!cfg_.move_units) {
    st = on_shard(sh, [&] {
      Shard* s = current_shard();
      Status r = s->stage_admit(c);
      if (r == Status::OK && c.phase != StageChain::DONE) r = s->stage_unit(c);
      s->stage_release(c);
      return r;
    });
  } else {
    if (final) debug_stage_point(StageChain::ADMIT, 0);
    st = on_shard(sh, [&] { return current_shard()->stage_admit(c); });
    // A run of units: each unit, when the chain goes on, queues the next
    // behind whatever the shard has waiting (its rings, I/O and injected
    // tasks run in between), with no round trip to this thread. The run
    // comes back here when the chain is done or refused, when the window
    // is full, or after every unit while a debug stop is armed.
    auto run_units = [&]() -> Status {
      Status out = Status::OK;
      on_shard_steps(sh, [&] {
        const u8 ph = c.phase;
        const Status r = current_shard()->stage_unit(c);
        SNC_TRACE("stage_unit slot=%u move=%llx final=%d phase=%s unit_us=%u put=%llu dropped=%llu pending=%llu "
                  "status=%s",
                  slot, (unsigned long long)move, final ? 1 : 0, StageChain::phase_name(ph),
                  c.unit_us.empty() ? 0u : c.unit_us.back(), (unsigned long long)c.put,
                  (unsigned long long)c.dropped, (unsigned long long)c.pending_bytes, status_name(r));
        out = r;
        return r != Status::OK || c.phase == StageChain::DONE || c.pending_bytes > c.window_bytes ||
               (final && debug_stage_armed_.load(std::memory_order_relaxed));
      });
      return out;
    };
    try {
      while (st == Status::OK && c.phase != StageChain::DONE) {
        if (final) debug_stage_point(c.phase, static_cast<u32>(c.phase_units[c.phase]));
        ++c.runs;
        st = run_units();
        // The window: wait (off the shard) for the oldest appended record
        // while too much of what the chain wrote is not yet durable.
        if (st == Status::OK && c.pending_bytes > c.window_bytes && !c.pending.empty()) {
          // Until enough of it is durable to bring it back under the window
          // (the oldest records first: durability is in LSN order).
          u64 left = c.pending_bytes;
          u64 lsn = 0;
          for (const auto& [l, b] : c.pending) {
            lsn = std::max(lsn, l);
            left -= b;
            if (left <= c.window_bytes) break;
          }
          ++window_waits;
          st = wait_lsn(sh, lsn, timeout_s);
        }
      }
    } catch (...) {
      // Every exit clears the registration (docs/MIGRATION_STAGING.md 3.2).
      on_shard(sh, [&] {
        current_shard()->stage_release(c);
        return 0;
      });
      throw;
    }
    on_shard(sh, [&] {
      current_shard()->stage_release(c);
      return 0;
    });
  }
  const u64 t1 = trace::now_ns();
  if (st == Status::OK) st = wait_lsn(sh, c.lsn, timeout_s);
  if (final && st == Status::OK) debug_stage_point(StageChain::DONE, 0);  // "reply"
  if (final) {
    // A stop point this chain never reached (its phase took fewer units)
    // must not fire in a later, unrelated move.
    std::lock_guard<std::mutex> g(stage_mu_);
    debug_stage_ = DebugStageStop{};
    debug_stage_armed_ = false;
  }
  // The reply's report walks the whole map: in bounded steps too (an
  // unchanged slot is the common case; a slot that keeps changing under
  // the walk falls back to one task).
  u64 report_units = 0, report_restarts = 0;
  if (cfg_.move_units) {
    Shard::ReportWalk w;
    w.slot = slot;
    const u64 unit_ns = c.unit_ns;
    bool walked = false;
    on_shard_steps(sh, [&] {
      ++report_units;
      walked = current_shard()->slot_report_unit(w, out, unit_ns);
      return walked || w.restarts > 8;
    });
    if (!walked) out = slot_report(slot);  // the slot kept changing under the walk
    report_restarts = w.restarts;
  } else {
    out = slot_report(slot);
  }
  out.authority = lineage();
  const u64 t2 = trace::now_ns();
  if (final && c.units != 0) {
    std::vector<u32> u = c.unit_us;
    std::sort(u.begin(), u.end());
    auto pct = [&](double p) { return u.empty() ? 0.0 : u[std::min(u.size() - 1, static_cast<std::size_t>(p * u.size()))] / 1e3; };
    char line[640];
    std::snprintf(line, sizeof(line),
                  "stage_chain slot=%u move=%llx objs=%zu status=%s units=%llu (check %llu put %llu scan %llu drop %llu "
                  "stage %llu) unit_ms p50=%.3f p95=%.3f p99=%.3f max=%.3f (%s) put=%llu dropped=%llu bytes=%llu "
                  "window_hw=%llu window_waits=%llu scan_restarts=%llu shard_ms=%.1f chain_ms=%.1f wait_ms=%.1f "
                  "listed_entries=%zu gone=%zu report_units=%llu report_restarts=%llu runs=%llu",
                  slot, (unsigned long long)move, objs.size(), status_name(st), (unsigned long long)c.units,
                  (unsigned long long)c.phase_units[StageChain::CHECK], (unsigned long long)c.phase_units[StageChain::PUT],
                  (unsigned long long)c.phase_units[StageChain::SCAN], (unsigned long long)c.phase_units[StageChain::DROP],
                  (unsigned long long)c.phase_units[StageChain::STAGE], pct(0.5), pct(0.95), pct(0.99),
                  c.max_unit_ns / 1e6, StageChain::phase_name(c.max_unit_phase), (unsigned long long)c.put, (unsigned long long)c.dropped,
                  (unsigned long long)c.bytes, (unsigned long long)c.pending_hw, (unsigned long long)window_waits,
                  (unsigned long long)c.scan_restarts, c.shard_ns / 1e6, (t1 - t0) / 1e6, (t2 - t1) / 1e6,
                  c.listed.size(), c.gone.size(), (unsigned long long)report_units,
                  (unsigned long long)report_restarts, (unsigned long long)c.runs);
    std::fprintf(stderr, "snc: %s\n", line);
    std::lock_guard<std::mutex> g(stage_mu_);
    last_stage_ = line;
  }
  SNC_TRACE("stage_end slot=%u move=%llx final=%d objs=%zu units=%llu max_unit_ms=%.3f chain_ms=%.1f wait_lsn_ms=%.1f "
            "index_ms=%.1f wal_ms=%.1f status=%s",
            slot, (unsigned long long)move, final ? 1 : 0, objs.size(), (unsigned long long)c.units, c.max_unit_ns / 1e6,
            (t1 - t0) / 1e6, (t2 - t1) / 1e6, c.index_ns / 1e6, c.log_ns / 1e6, status_name(st));
  return st;
}

void Engine::debug_stage_stop(int phase, u32 unit, bool crash, u32 hold_ms) {
  std::lock_guard<std::mutex> g(stage_mu_);
  debug_stage_ = DebugStageStop{phase, unit, hold_ms, crash};
  debug_stage_armed_ = true;
  debug_stage_released_ = false;
}

void Engine::debug_mint_from(u64 lease) {
  Op op(*this);
  if (!op) throw std::logic_error("debug_mint_from: not running");
  run_on_all_([lease](u16 s) { current_shard()->set_lease(lease + s); });
}

void Engine::debug_stage_release() {
  std::lock_guard<std::mutex> g(stage_mu_);
  debug_stage_released_ = true;
  debug_stage_cv_.notify_all();
}

std::string Engine::last_stage_report() const {
  std::lock_guard<std::mutex> g(stage_mu_);
  return last_stage_;
}

void Engine::debug_stage_point(int phase, u32 unit) {
  DebugStageStop d;
  {
    std::lock_guard<std::mutex> g(stage_mu_);
    if (debug_stage_.phase != phase || debug_stage_.unit != unit) return;
    d = debug_stage_;
    debug_stage_ = DebugStageStop{};  // once
    debug_stage_armed_ = false;
  }
  const char* name = phase == StageChain::DONE ? "reply" : StageChain::phase_name(static_cast<u8>(phase));
  if (d.crash) {
    std::fprintf(stderr, "debug: stage chain crash before %s unit %u\n", name, unit);
    std::fflush(stderr);
    _exit(9);
  }
  std::fprintf(stderr, "debug: stage chain held (up to %u ms) before %s unit %u\n", d.hold_ms, name, unit);
  std::unique_lock<std::mutex> g(stage_mu_);
  debug_stage_cv_.wait_for(g, std::chrono::milliseconds(d.hold_ms), [this] { return debug_stage_released_; });
}

// Idempotent: the file is switched first, then the superblock, so a crash
// between them leaves OLD and NEW, refused without the flag, finished with it.
// Checks only, and the superblock record in memory: the writes wait until
// nothing is left to refuse. True: the lease_authority file names OLD.
bool Engine::rebind_authority_(const std::string& dir) {
  const u64 old_id = cfg_.rebind_old, new_id = cfg_.rebind_new;
  u64 file = 0;
  const AuthorityRead fr = read_lease_authority(dir, file);
  if (fr == AuthorityRead::DAMAGED) throw std::runtime_error("damaged lease_authority file in " + dir + ": reseed this directory");
  const bool has_file = fr == AuthorityRead::OK;
  for (u64 v : {sb_.lease_authority, has_file ? file : 0}) {
    if (v != 0 && v != old_id && v != new_id) {
      throw std::runtime_error("--rebind-authority: this directory records another lease authority");
    }
  }
  if (sb_.lease_authority == 0 && !has_file) throw std::runtime_error(kNoRebindRecord);
  if (sb_.lease_authority != old_id && !(has_file && file == old_id)) return false;  // already rebound
  if (lease_high_water(dir, sb_) > cfg_.rebind_floor) {
    throw std::runtime_error("--rebind-authority: this directory used leases above the refound floor: reseed it");
  }
  if (sb_.lease_authority == old_id) sb_.lease_authority = new_id;
  return has_file && file == old_id;
}

u64 Engine::take_lease_block(u16 n, u64& lo, u64& hi) {
  u64 authority = 0;
  if (!cfg_.lease_blocks(n, lo, hi, authority) || hi <= lo || hi - lo < n ||
      lo < kFirstBlockLease || hi > (u64{1} << 56)) {
    throw std::runtime_error("no mint lease block from the lease authority");
  }
  if (authority == 0) throw std::runtime_error("the lease authority has no identity");
  if (authority != cfg_.lease_authority) {
    throw std::runtime_error("the lease authority is not the one this cluster names");
  }
  if (sb_.lease_authority != 0 && authority != sb_.lease_authority) {
    throw std::runtime_error("the lease authority is not the one this directory took blocks from");
  }
  // Below what this directory already used: another authority, or one rolled back.
  if (lo < std::max(sb_.lease_hi, sb_.next_lease)) {
    throw std::runtime_error("the lease authority gave a block below one this directory used");
  }
  return authority;
}

void Engine::withdraw() {
  clear_alone();
  record_.term.store(0, std::memory_order_release);
  if (state_ && running_) state_->fenced.store(true);
}

bool Engine::fenced() const { return state_ && state_->fenced.load(); }

void Engine::debug_pause_replication(bool on) { repl::set_debug_pause(on); }
void Engine::debug_stall_catchup_reads(bool on) { repl::set_debug_stall_reads(on); }
void Engine::debug_hold_wal(u16 shard, bool on) { debug_hold_wal_flush(shard, on); }
void Engine::debug_ckpt_walk_limit(u64 limit) { snc::debug_ckpt_walk_limit(limit); }
void Engine::debug_ckpt_hold_writes(bool on) { snc::debug_ckpt_hold_writes(on); }
void Engine::debug_ckpt_defer_writes(bool on) { snc::debug_ckpt_defer_writes(on); }
void Engine::debug_ckpt_release_writes(u32 n, bool newest_first) { snc::debug_ckpt_release_writes(n, newest_first); }
void Engine::debug_ckpt_fail_write(u64 index, int mode) { snc::debug_ckpt_fail_write(index, mode); }
void Engine::debug_ckpt_hold_sync(bool on) { snc::debug_ckpt_hold_sync(on); }
void Engine::debug_ckpt_release_syncs(u32 n) { snc::debug_ckpt_release_syncs(n); }
void Engine::debug_ckpt_fail_sync(u16 shard) { snc::debug_ckpt_fail_sync(shard); }
void Engine::debug_ckpt_hold_commit(bool on) { g_debug_ckpt_hold_commit.store(on); }
bool Engine::debug_ckpt_commit_reached() { return g_debug_ckpt_commit_reached.load(); }
void Engine::debug_ckpt_hold_superblock(bool on) { g_debug_ckpt_hold_sb.store(on); }
bool Engine::debug_ckpt_superblock_reached() { return g_debug_ckpt_sb_reached.load(); }
void Engine::debug_force_sync_io(bool on) { sri_debug_force_sync_io(on); }

bool Engine::replicating() const { return state_ && state_->replicating.load(); }

Engine::ReplStatus Engine::replication_status() const {
  ReplStatus st;
  st.shards = cfg_.runtime.n_shards;
  Op op(*this);
  st.term = term();
  if (!op || !running_) return st;
  std::mutex mu;
  std::latch done(st.shards);
  for (u16 s = 0; s < st.shards; ++s) {
    submit_(s, [&] {
      Shard::ReplSummary r = current_shard()->repl_summary();
      {
        std::lock_guard<std::mutex> g(mu);
        st.role = std::max(st.role, r.role);
        st.live += r.live;
        st.degraded += r.degraded;
        st.blocked += r.blocked;
        st.ready += r.ready;
        st.regressed += r.regressed;
        st.proven += r.proven;
        st.ha += r.ha;
        st.wait += r.wait;
      }
      done.count_down();
    });
  }
  done.wait();
  if (term() != st.term) st.proven = 0;  // adopted meanwhile: no proof is of one term for certain
  return st;
}

GaugeSnapshot Engine::gauges(u16 shard) const {
  if (!state_ || !state_->gauges || shard >= cfg_.runtime.n_shards) return GaugeSnapshot{};
  return state_->gauges[shard].read();
}

const NodeCkptGauges& Engine::checkpoint_gauges() const {
  static const NodeCkptGauges none;
  return state_ ? state_->node_ckpt : none;
}

Engine::SyncTokenStats Engine::sync_tokens() const {
  SyncTokenStats st;
  if (!state_) return st;
  const SyncTokens& t = state_->sync_tokens;
  const SyncTokens::Snapshot s = t.snapshot();
  st.limit = t.limit;
  st.requests = s.requests;
  st.grants = s.grants;
  st.releases = s.releases;
  st.active = s.active;
  st.waiting = s.waiting;
  st.active_peak = t.active_peak.load(std::memory_order_acquire);
  st.waiting_peak = t.waiting_peak.load(std::memory_order_acquire);
  st.wait_max_us = t.wait_max_us.load(std::memory_order_acquire);
  st.syncs_inflight = t.inflight.load(std::memory_order_acquire);
  st.syncs_inflight_peak = t.inflight_peak.load(std::memory_order_acquire);
  return st;
}

ShardStats Engine::stats(u16 shard) const {
  // Not running: once STOPPED, the values each shard left at stop (its
  // worker wrote them before the runtime joined it, and STOPPED is set
  // under life_mu_ after that, which this read takes); while STARTING or
  // STOPPING, zeros (the workers may be writing them). Never blocks.
  Op op(*this);
  if (!op || !running_) {
    if (lifecycle() == Lifecycle::STOPPED) return state_->final_stats.at(shard);
    return ShardStats{};
  }
  // Read on the owning thread: shard state is single-writer.
  ShardStats out;
  std::latch done(1);
  submit_(shard, [&] {
    out = current_shard()->stats();
    done.count_down();
  });
  done.wait();
  return out;
}

void Engine::for_each_object(u16 shard, const std::function<void(const ObjectHeader&)>& fn) {
  Op op(*this);
  if (!op) return;  // not running: nothing visited
  std::latch done(1);
  submit_(shard, [&] {
    current_shard()->for_each_object(fn);
    done.count_down();
  });
  done.wait();
}

void Engine::for_each_served_object(u16 shard, const std::function<void(const ObjectHeader&)>& fn) {
  Op op(*this);
  if (!op) return;  // not running: nothing visited
  std::latch done(1);
  submit_(shard, [&] {
    Shard* sh = current_shard();
    if (!sh->is_standby() && !sh->withdrawn()) {
      sh->for_each_object([&](const ObjectHeader& h) {
        if (sh->serving(slot_of(h.id))) fn(h);
      });
    }
    done.count_down();
  });
  done.wait();
}

}  // namespace snc
