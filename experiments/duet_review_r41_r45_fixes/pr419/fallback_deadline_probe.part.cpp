// Added to a copy of tests/test_tls_keep.cpp at b0f43ed2. Two more edits:
// Server sleeps PRE_HS_MS before its TLS handshake on connection n>=2;
// main() runs probe_tests() for mode "probe", using conn's cert lifetimes.
// Build: as test_tls_keep plus -I tests; run PRE_HS_MS=.. REPLY_MS=.. BUDGET_MS=400 ./probe probe

void probe_tests() {
  using clk = std::chrono::steady_clock;
  std::string r;
  // Refused KEEP, then a one-shot whose TLS handshake (server side) and reply are each delayed.
  Server s([](int fd, int n) {
    std::string line;
    if (!ha::read_line(fd, line, 3000)) return;
    if (n == 1) { ha::write_all(fd, "NO keep full\n"); return; }
    std::this_thread::sleep_for(std::chrono::milliseconds(atoi(getenv("REPLY_MS"))));
    ha::write_all(fd, line + "-oneshot\n");
  });
  ha::Conn c("127.0.0.1", s.port, true);
  const int budget = atoi(getenv("BUDGET_MS"));
  const auto t0 = clk::now();
  const bool ok = c.ask("PING", r, budget);
  const long ms = std::chrono::duration_cast<std::chrono::milliseconds>(clk::now() - t0).count();
  std::printf("PROBE budget=%d ok=%d elapsed_ms=%ld reply=%s\n", budget, ok, ms, r.c_str());
}
