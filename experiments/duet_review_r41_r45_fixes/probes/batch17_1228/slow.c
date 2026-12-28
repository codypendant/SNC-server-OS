#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/types.h>
/* DUET_SLOW=fsync: 80 ms per fdatasync/fsync; write: 50 ms per pwrite/pwrite64/pwritev; hang: fdatasync never
   returns after DUET_HANG_AFTER calls (default 200). */
static int mode(void){const char*m=getenv("DUET_SLOW");if(!m)return 0;if(!strcmp(m,"fsync"))return 1;if(!strcmp(m,"write"))return 2;if(!strcmp(m,"hang"))return 3;return 0;}
static int calls;
static void maybe_hang(void){ if(mode()==3){ const char*a=getenv("DUET_HANG_AFTER"); int n=a?atoi(a):200; if(__atomic_add_fetch(&calls,1,__ATOMIC_SEQ_CST)>n) for(;;) pause(); } }
int fdatasync(int fd){ static int(*n)(int); if(!n)n=dlsym(RTLD_NEXT,"fdatasync"); if(mode()==1)usleep(80000); maybe_hang(); return n(fd);}
int fsync(int fd){ static int(*n)(int); if(!n)n=dlsym(RTLD_NEXT,"fsync"); if(mode()==1)usleep(80000); maybe_hang(); return n(fd);}
ssize_t pwrite64(int fd,const void*b,size_t s,off_t o){ static ssize_t(*n)(int,const void*,size_t,off_t); if(!n)n=dlsym(RTLD_NEXT,"pwrite64"); if(mode()==2)usleep(50000); return n(fd,b,s,o);}
ssize_t pwrite(int fd,const void*b,size_t s,off_t o){ static ssize_t(*n)(int,const void*,size_t,off_t); if(!n)n=dlsym(RTLD_NEXT,"pwrite"); if(mode()==2)usleep(50000); return n(fd,b,s,o);}
