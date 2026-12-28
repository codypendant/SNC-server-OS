// Duet probe: _exit(99) at the Nth file-namespace call (unlink/unlinkat/rename/renameat/renameat2/rmdir) under the
// data dir, after (default) or before (DUET_BEFORE) the call. DUET_LOG=path appends each counted call.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static int n;
static int hit(const char *what, const char *p, const char *q) {
  const char *dd = getenv("DUET_DIR");
  if (!dd || !p || !strstr(p, dd)) return 0;
  ++n;
  const char *lg = getenv("DUET_LOG");
  if (lg) { FILE *f = fopen(lg, "a"); if (f) { fprintf(f, "%d %s %s %s\n", n, what, p, q ? q : ""); fclose(f); } }
  const char *k = getenv("DUET_N");
  return k && atoi(k) == n;
}
#define BODY(call, ...) int h = hit(__VA_ARGS__); if (h && getenv("DUET_BEFORE")) _exit(99); int r = call; if (h) _exit(99); return r;
int unlink(const char *p) { int (*f)(const char *) = dlsym(RTLD_NEXT, "unlink"); BODY(f(p), "unlink", p, 0) }
int rmdir(const char *p) { int (*f)(const char *) = dlsym(RTLD_NEXT, "rmdir"); BODY(f(p), "rmdir", p, 0) }
int rename(const char *a, const char *b) { int (*f)(const char *, const char *) = dlsym(RTLD_NEXT, "rename"); BODY(f(a, b), "rename", a, b) }
int renameat(int x, const char *a, int y, const char *b) { int (*f)(int, const char *, int, const char *) = dlsym(RTLD_NEXT, "renameat"); BODY(f(x, a, y, b), "renameat", a, b) }
int renameat2(int x, const char *a, int y, const char *b, unsigned fl) { int (*f)(int, const char *, int, const char *, unsigned) = dlsym(RTLD_NEXT, "renameat2"); BODY(f(x, a, y, b, fl), "renameat2", a, b) }
int unlinkat(int x, const char *p, int fl) { int (*f)(int, const char *, int) = dlsym(RTLD_NEXT, "unlinkat"); BODY(f(x, p, fl), "unlinkat", p, 0) }
