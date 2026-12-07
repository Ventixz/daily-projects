/* A tiny test harness: CHECK records a failure and carries on. */
#ifndef BBFS_CHECK_H
#define BBFS_CHECK_H

#include <errno.h>
#include <stdio.h>
#include <string.h>

static int checks_run, checks_failed;

#define CHECK(cond)                                                          \
    do {                                                                     \
        checks_run++;                                                        \
        if (!(cond)) {                                                       \
            checks_failed++;                                                 \
            fprintf(stderr, "  FAIL %s:%d: %s (errno=%s)\n", __FILE__,       \
                    __LINE__, #cond, strerrorname_np(errno) ? strerrorname_np(errno) : "0"); \
        }                                                                    \
    } while (0)

#define CHECK_EQ(a, b)                                                       \
    do {                                                                     \
        long long a_ = (long long)(a), b_ = (long long)(b);                  \
        checks_run++;                                                        \
        if (a_ != b_) {                                                      \
            checks_failed++;                                                 \
            fprintf(stderr, "  FAIL %s:%d: %s == %s (%lld != %lld)\n",       \
                    __FILE__, __LINE__, #a, #b, a_, b_);                     \
        }                                                                    \
    } while (0)

/* Expects a call to fail with -1 and a given errno. */
#define CHECK_ERR(call, err)                                                 \
    do {                                                                     \
        errno = 0;                                                           \
        long long r_ = (long long)(call);                                    \
        int e_ = errno;                                                      \
        checks_run++;                                                        \
        if (r_ != -1 || e_ != (err)) {                                       \
            checks_failed++;                                                 \
            fprintf(stderr, "  FAIL %s:%d: %s -> %lld errno=%s, want %s\n",  \
                    __FILE__, __LINE__, #call, r_,                           \
                    strerrorname_np(e_) ? strerrorname_np(e_) : "0",         \
                    strerrorname_np(err));                                   \
        }                                                                    \
    } while (0)

#define RUN(fn)                                                              \
    do {                                                                     \
        int before_ = checks_failed;                                         \
        fn();                                                                \
        printf("%-34s %s\n", #fn, checks_failed == before_ ? "ok" : "FAILED"); \
        fflush(stdout);                                                      \
    } while (0)

static int checks_report(void)
{
    printf("\n%d checks, %d failed\n", checks_run, checks_failed);
    return checks_failed ? 1 : 0;
}

#endif
