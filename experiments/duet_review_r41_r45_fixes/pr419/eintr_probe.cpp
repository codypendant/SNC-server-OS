#include "ha.h"
#include <csignal>
#include <pthread.h>
#include <sys/socket.h>
#include <thread>
#include <cstdio>
static void h(int) {}
int main() {
  struct sigaction sa{}; sa.sa_handler = h; sigaction(SIGUSR1, &sa, nullptr);
  int sv[2]; socketpair(AF_UNIX, SOCK_STREAM, 0, sv);
  for (int withdata = 0; withdata < 2; ++withdata) {
    pthread_t me = pthread_self();
    std::thread t([&] { for (int i = 0; i < 4; ++i) { std::this_thread::sleep_for(std::chrono::milliseconds(50)); pthread_kill(me, SIGUSR1); }
                        if (withdata) { std::this_thread::sleep_for(std::chrono::milliseconds(30)); ::write(sv[1], "OK\n", 3); } });
    std::string out; auto t0 = std::chrono::steady_clock::now();
    bool ok = snc::ha::read_line(sv[0], out, 100);
    long ms = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - t0).count();
    t.join();
    std::printf("EINTR withdata=%d ok=%d elapsed_ms=%ld\n", withdata, ok, ms);
    std::string drain; snc::ha::read_line(sv[0], drain, 300);
  }
}
