// Runs a script of ring calls on one thread and prints every answer, for the Rust ring's differential test
// (rust/tests/ring.rs). Shard 0 sends, shard 1 receives. Includes the runtime's source to reach its internals.
#include "../src/native/runtime.cpp"

#include <iostream>
#include <string>

using namespace snc;

int main() {
  NativeRuntime::Impl rt;
  rt.cfg.n_shards = 2;
  std::cin >> rt.cfg.ring_slots >> rt.cfg.overflow_limit >> rt.cfg.batch_in;
  std::string got;
  rt.hooks.user = &got;
  rt.hooks.on_message = [](void* v, const Msg& m) {
    auto& s = *static_cast<std::string*>(v);
    if (!s.empty()) s += ", ";
    s += std::to_string(m.req_id);
  };
  Ring ring(rt.cfg.ring_slots);
  for (u16 i = 0; i < 2; ++i) {
    auto w = std::make_unique<Worker>();
    w->id = i;
    w->efd = eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC);
    w->overflow.resize(2);
    w->touched_flag.assign(2, 0);
    rt.workers.push_back(std::move(w));
  }
  Worker& a = *rt.workers[0];
  Worker& b = *rt.workers[1];
  a.outbound = {nullptr, &ring};
  b.inbound = {&ring, nullptr};
  tl_worker = &a;
  tl_rt = &rt;

  u64 id = 0;
  for (std::string c; std::cin >> c;) {
    if (c == "send" || c == "deliver") {
      const bool must = c == "deliver";
      Msg m{};
      m.req_id = id++;
      bool ok;
      if (m.req_id % 2) {
        ok = sri_send(1, m, must);
      } else {
        Msg* p = sri_claim(1, must);
        ok = p != nullptr;
        if (ok) {
          *p = m;
          sri_commit(1, p);
        }
      }
      if (!must) std::cout << ok << '\n';
    } else if (c == "publish") {
      sri_publish(1);
    } else if (c == "flush") {
      rt.publish_all(a);
      u64 n = 0;
      const bool woken = ::read(b.efd, &n, sizeof(n)) == sizeof(n);
      std::cout << (woken ? n : 0) << ' ' << !a.touched.empty() << ' ' << sri_overflow_queued() << '\n';
    } else if (c == "drain") {
      got.clear();
      rt.drain(b, 0);
      std::cout << '[' << got << "]\n";
    } else if (c == "sleep") {
      const bool idle = !ring.has_pending_for_consumer();
      b.sleeping = idle;
      std::cout << idle << '\n';
    } else {
      b.sleeping = false;
    }
  }
  std::cout << ring.stats.msgs << ' ' << ring.stats.full_events << ' ' << ring.stats.refused << '\n';
}
