// LD_PRELOAD shim: time() returns the real time plus an offset for processes
// whose command line contains a pattern. SNC_SKEW_FILE holds lines
// "PATTERN SECONDS", read on every call so a test can step the clock.
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static char cmd[8192];
static int cmd_len = -1;

static long offset(void) {
  const char* f = getenv("SNC_SKEW_FILE");
  if (!f) return 0;
  if (cmd_len < 0) {
    int fd = open("/proc/self/cmdline", O_RDONLY);
    cmd_len = fd < 0 ? 0 : (int)read(fd, cmd, sizeof(cmd) - 1);
    if (fd >= 0) close(fd);
    for (int i = 0; i < cmd_len; ++i)
      if (cmd[i] == 0) cmd[i] = ' ';
    cmd[cmd_len > 0 ? cmd_len : 0] = 0;
  }
  FILE* in = fopen(f, "r");
  if (!in) return 0;
  char pat[1024];
  long s, out = 0;
  while (fscanf(in, "%1023s %ld", pat, &s) == 2)
    if (strstr(cmd, pat)) {
      out = s;
      break;
    }
  fclose(in);
  return out;
}

time_t time(time_t* t) {
  struct timespec ts;
  clock_gettime(CLOCK_REALTIME, &ts);
  time_t v = ts.tv_sec + offset();
  if (t) *t = v;
  return v;
}
