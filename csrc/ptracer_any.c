#define _GNU_SOURCE
#include <sys/prctl.h>

#ifndef PR_SET_PTRACER
#define PR_SET_PTRACER 0x59616d61
#endif

#ifndef PR_SET_PTRACER_ANY
#define PR_SET_PTRACER_ANY ((unsigned long)-1)
#endif

/*
 * Allow same-UID sibling processes (e.g. `wx init` / `wx key extract` inside
 * the container) to read /proc/<pid>/mem even on Linux hosts where Yama
 * kernel.yama.ptrace_scope = 1 and without granting CAP_SYS_PTRACE.
 */
__attribute__((constructor)) static void allow_same_uid_ptracer(void) {
    prctl(PR_SET_DUMPABLE, 1, 0, 0, 0);
    prctl(PR_SET_PTRACER, PR_SET_PTRACER_ANY, 0, 0, 0);
}
