// Preloaded into a server by differential.rs: the sync of a checkpoint's part takes milliseconds on any disk.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <unistd.h>

int fsync(int fd) {  // Rust, in the thread that writes the part
  usleep(5000);
  return ((int (*)(int))dlsym(RTLD_NEXT, "fsync"))(fd);
}

int sched_yield(void) {  // C++, whose shard calls it while a write or sync of its own is under way
  return usleep(1000);
}
