// NetServer: one ConnSet per shard, polled from the shard's own loop. Every
// request goes through the ordinary API on the shard that received it, so a
// request for another shard's object takes the cross-shard path (and the
// response says so); a request sent to the owner never leaves its core.
#include <atomic>
#include <cstring>
#include <memory>

#include "snc/net.h"
#include "snc/snc.h"

namespace snc::net {

struct NetServer::PerShard {
  explicit PerShard(const std::string& host, u16 port)
      : cs(host, port, &PerShard::on_request, this) {
    cs.set_on_batch([](void*, const ObjectID* ids, u32 n) { prefetch(ids, n); });
  }

  struct Req {
    PerShard* ps;
    ConnSet::Conn* conn;
    u64 req_id;
    bool forwarded;
    ObjectID session;  // null: not sequenced
  };

  static void on_request(void* user, ConnSet::Conn* c, const wire::ReqHeader& h, ByteView args);
  static void on_done(void* ctx, const ExecResult& r);
  static void on_index(void* ctx, Status s, const ObjectID* ids, u32 n);
  Req* get_req() {
    if (free_reqs.empty()) {
      all_reqs.push_back(std::make_unique<Req>());
      return all_reqs.back().get();
    }
    Req* r = free_reqs.back();
    free_reqs.pop_back();
    return r;
  }

  ConnSet cs;
  bool watched = false;
  u64 requests = 0, forwarded = 0;
  std::vector<std::unique_ptr<Req>> all_reqs;
  std::vector<Req*> free_reqs;
};

namespace {
std::atomic<bool> g_drop_answers{false};
std::atomic<u64> g_dropped{0};

wire::RespHeader resp_header(u64 req_id, Status s, const ObjectID& id, u32 body_len) {
  wire::RespHeader h{};
  h.len = static_cast<u32>(sizeof(h)) + body_len;
  h.kind = wire::Kind::RESP;
  h.status = static_cast<u16>(s);
  h.req_id = req_id;
  h.id = id;
  h.owner = owner_of(id);
  h.map_epoch = slot_map().epoch;
  return h;
}
}  // namespace

void NetServer::PerShard::on_request(void* user, ConnSet::Conn* c, const wire::ReqHeader& h,
                                     ByteView args) {
  auto* ps = static_cast<PerShard*>(user);
  ++ps->requests;
  if (h.kind == wire::Kind::TOPOLOGY) {
    const SlotMap& m = slot_map();
    wire::TopologyBody b{};
    b.map_epoch = m.epoch;
    b.n_shards = m.n_shards;
    std::memcpy(b.owner, m.owner.data(), sizeof(b.owner));
    ps->cs.respond(c, resp_header(h.req_id, Status::OK, kNullId, sizeof(b)), ByteView(&b, sizeof(b)));
    return;
  }
  if (h.kind == wire::Kind::CLUSTER) {
    const ClusterMap* m = cluster_map();
    u16 members = 0;
    if (m) {
      for (const ClusterGroup& g : m->groups) members = static_cast<u16>(members + g.members.size());
    }
    std::vector<u8> body(sizeof(wire::ClusterBody) + members * sizeof(wire::ClusterEntry));
    auto* b = reinterpret_cast<wire::ClusterBody*>(body.data());
    if (m) {
      b->crc = m->crc();
      b->n_groups = static_cast<u16>(m->groups.size());
      b->group_id = group_id();
      b->epoch = m->epoch;
      b->n_members = members;
      std::memcpy(b->group_of, m->group_of.data(), kSlots);
      auto* e = reinterpret_cast<wire::ClusterEntry*>(b + 1);
      for (u16 g = 0; g < m->groups.size(); ++g) {
        for (const ClusterMember& mem : m->groups[g].members) {
          std::strncpy(e->host, mem.host.c_str(), sizeof(e->host) - 1);
          e->client_port = mem.client_port;
          e->n_shards = m->groups[g].n_shards;
          e->group = g;
          ++e;
        }
      }
    }
    ps->cs.respond(c, resp_header(h.req_id, Status::OK, kNullId, static_cast<u32>(body.size())),
                   ByteView(body.data(), static_cast<u32>(body.size())));
    return;
  }
  if (h.kind == wire::Kind::INDEX) {
    // index_lookup as it is (docs/EXPERIMENTAL_BASELINE.md X1).
    wire::IndexQueryBody q{};
    if (args.len >= sizeof(q)) std::memcpy(&q, args.data, sizeof(q));
    if ((h.flags & wire::kReqSequenced) || args.len < sizeof(q) || q.max_results < 1 ||
        q.max_results > wire::kMaxIndexResults || q.reserved != 0) {
      ps->cs.respond(c, resp_header(h.req_id, Status::E_BAD_ARGS, kNullId, 0), {});
      return;
    }
    Req* r = ps->get_req();
    r->ps = ps;
    r->conn = c;
    r->req_id = h.req_id;
    r->forwarded = false;
    r->session = kNullId;
    ConnSet::hold(c);
    index_lookup(h.op, ByteView(args.data + sizeof(q), args.len - static_cast<u32>(sizeof(q))), q.max_results,
                 &PerShard::on_index, r);
    return;
  }
  if (h.kind == wire::Kind::OPEN && (h.flags != 0 || args.len != 0)) {
    ps->cs.respond(c, resp_header(h.req_id, Status::E_BAD_ARGS, kNullId, 0), {});
    return;
  }
  ExecOptions opts;
  opts.expected_version = h.expected_version;
  opts.allow_undurable = h.flags & wire::kReqAllowUndurable;
  if (h.flags & wire::kReqApplied) opts.durability = Durability::APPLIED;
  if (h.flags & wire::kReqSequenced) {
    wire::SeqPrefix sp{};
    if (args.len >= sizeof(sp)) std::memcpy(&sp, args.data, sizeof(sp));
    if (sp.session.is_null()) {
      ps->cs.respond(c, resp_header(h.req_id, Status::E_BAD_ARGS, kNullId, 0), {});
      return;
    }
    if (!newest_connection(sp.session, ConnSet::number(c))) return ps->cs.close(c);
    opts.session = sp.session;
    opts.seq = sp.seq;
    args = ByteView(args.data + sizeof(sp), args.len - static_cast<u32>(sizeof(sp)));
  }

  Req* r = ps->get_req();
  r->ps = ps;
  r->conn = c;
  r->req_id = h.req_id;
  r->session = opts.session;
  r->forwarded = h.kind != wire::Kind::OPEN && (h.kind != wire::Kind::CREATE || !h.target.is_null()) &&
                 owner_of(h.target) != sri_shard_id();
  ps->forwarded += r->forwarded;
  ConnSet::hold(c);
  switch (h.kind) {
    case wire::Kind::EXEC: execute(h.target, h.op, args, opts, on_done, r); break;
    case wire::Kind::CREATE:
      if (h.target.is_null()) {
        create(h.op, args, opts, on_done, r);
      } else {
        create_near(h.target, h.op, args, opts, on_done, r);
      }
      break;
    case wire::Kind::DELETE: remove(h.target, opts, on_done, r); break;
    case wire::Kind::OPEN: open_session(on_done, r); break;
    default: {
      ExecResult bad;
      bad.status = Status::E_BAD_ARGS;
      bad.id = h.target;
      on_done(r, bad);
    }
  }
}

void NetServer::PerShard::on_done(void* ctx, const ExecResult& r) {
  auto* q = static_cast<Req*>(ctx);
  PerShard* ps = q->ps;
  wire::RespHeader h = resp_header(q->req_id, r.status, r.id, r.result.len);
  h.app_code = r.app_code;
  h.version = r.version;
  if (r.durable) h.flags |= wire::kRespDurable;
  if (q->forwarded) h.flags |= wire::kRespForwarded;
  if (r.replayed) h.flags |= wire::kRespReplayed;
  // A later request run on this connection would make this one, sent again, read as decided.
  if (!q->session.is_null() && r.status == Status::E_STALE) (void)newest_connection(q->session, ConnSet::number(q->conn) + 1);
  if (!q->session.is_null() && g_drop_answers.load(std::memory_order_relaxed)) {
    g_dropped.fetch_add(1, std::memory_order_relaxed);  // tests: the answer is "lost"
  } else {
    ps->cs.respond(q->conn, h, r.result);
  }
  ConnSet::release(q->conn);
  ps->free_reqs.push_back(q);
}

void NetServer::PerShard::on_index(void* ctx, Status s, const ObjectID* ids, u32 n) {
  auto* q = static_cast<Req*>(ctx);
  PerShard* ps = q->ps;
  // A partial gather (a shard overloaded or out of memory) answers its
  // error with no IDs, never a silently short list.
  const u32 len = s == Status::OK ? n * static_cast<u32>(sizeof(ObjectID)) : 0;
  ps->cs.respond(q->conn, resp_header(q->req_id, s, kNullId, len), ByteView(ids, len));
  ConnSet::release(q->conn);
  ps->free_reqs.push_back(q);
}

NetServer::NetServer(const Config& cfg, u16 n_shards) : cfg_(cfg) {
  for (u16 s = 0; s < n_shards; ++s) {
    shards_.push_back(std::make_unique<PerShard>(cfg.host, static_cast<u16>(cfg.base_port + s)));
  }
}

NetServer::~NetServer() = default;

void NetServer::debug_drop_answers(bool on) { g_drop_answers.store(on, std::memory_order_relaxed); }

u64 NetServer::debug_dropped() { return g_dropped.load(std::memory_order_relaxed); }

bool NetServer::poll_hook(void* self, u16 shard) {
  PerShard& ps = *static_cast<NetServer*>(self)->shards_[shard];
  if (!ps.watched) {
    sri_watch_fd(ps.cs.wait_fd());
    ps.watched = true;
  }
  return ps.cs.poll();
}

NetServer::Stats NetServer::stats(u16 shard) const {
  const PerShard& ps = *shards_.at(shard);
  Stats s;
  s.conn = ps.cs.stats();
  s.requests = ps.requests;
  s.forwarded = ps.forwarded;
  return s;
}

}  // namespace snc::net
