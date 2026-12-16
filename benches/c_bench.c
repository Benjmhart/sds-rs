#define _POSIX_C_SOURCE 200809L
#include "sds.h"

#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static volatile uint64_t checksum;
static double now_seconds(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static void append(size_t iterations, size_t samples) {
    static const char chunk[64] = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ_";
    size_t sample;
    for (sample = 0; sample < samples; ++sample) {
        size_t i; double start = now_seconds(); checksum = 0;
        for (i = 0; i < iterations; ++i) {
            int j; sds value = sdsnewlen("", 0);
            for (j = 0; j < 100; ++j) value = sdscatlen(value, chunk, sizeof(chunk));
            checksum += sdslen(value) + sdsAllocSize(value) + sdsavail(value) + (unsigned char)value[sdslen(value) - 1];
            sdsfree(value);
        }
        printf("c,append,%.9f,%zu,%" PRIu64 "\n", now_seconds() - start, iterations, checksum);
    }
}
static void edit(size_t iterations, size_t samples) {
    static const char initial[] = "  hello dynamic strings  ";
    size_t sample;
    for (sample = 0; sample < samples; ++sample) {
        size_t i; double start = now_seconds(); checksum = 0;
        for (i = 0; i < iterations; ++i) {
            sds value = sdsnew(initial);
            value = sdsMakeRoomFor(value, 4096);
            memset(value + sdslen(value), 'x', 10); sdsIncrLen(value, 10);
            value = sdstrim(value, " x"); sdsrange(value, 1, -1);
            value = sdsRemoveFreeSpace(value);
            checksum += sdslen(value) + sdsAllocSize(value) + sdsavail(value) + (unsigned char)value[0] + (value[-1] & SDS_TYPE_MASK);
            sdsfree(value);
        }
        printf("c,edit,%.9f,%zu,%" PRIu64 "\n", now_seconds() - start, iterations, checksum);
    }
}
static void split(size_t iterations, size_t samples) {
    static const char input[] = "alpha,beta,gamma,delta,epsilon,zeta,eta,theta,iota,kappa,lambda,mu";
    size_t sample;
    for (sample = 0; sample < samples; ++sample) {
        size_t i; double start = now_seconds(); checksum = 0;
        for (i = 0; i < iterations; ++i) {
            int count = 0, j; sds *tokens = sdssplitlen(input, (int)strlen(input), ",", 1, &count);
            for (j = 0; j < count; ++j) checksum += sdslen(tokens[j]) + sdsAllocSize(tokens[j]);
            checksum += (unsigned)count; sdsfreesplitres(tokens, count);
        }
        printf("c,split,%.9f,%zu,%" PRIu64 "\n", now_seconds() - start, iterations, checksum);
    }
}
int main(int argc, char **argv) {
    size_t iterations, samples;
    if (argc != 3) return 2;
    iterations = strtoull(argv[1], NULL, 10); samples = strtoull(argv[2], NULL, 10);
    if (!iterations || !samples) return 3;
    append(iterations, samples); edit(iterations, samples); split(iterations, samples);
    return 0;
}
