// Preloaded into a server without a data directory by differential.rs: it ends at its first sync.
#include <stdlib.h>

int fsync(int fd) { abort(); }
int fdatasync(int fd) { abort(); }
