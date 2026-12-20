#define _POSIX_C_SOURCE 200809L
#include "sds.h"

#include <inttypes.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int hex_digit(char c) { return c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1; }
static unsigned char *decode(const char *text, size_t *length) {
    size_t digits = strlen(text), i; unsigned char *out;
    if (!strcmp(text, "-")) digits = 0;
    if (digits % 2) return NULL;
    *length = digits / 2; out = (unsigned char *)malloc(*length + 1); if (!out) return NULL;
    for (i = 0; i < *length; ++i) {
        int hi = hex_digit(text[i * 2]), lo = hex_digit(text[i * 2 + 1]);
        if (hi < 0 || lo < 0) { free(out); return NULL; }
        out[i] = (unsigned char)((hi << 4) | lo);
    }
    out[*length] = 0; return out;
}
static void hex(const unsigned char *data, size_t len) {
    static const char digits[] = "0123456789abcdef"; size_t i;
    if (!len) { putchar('-'); return; }
    for (i = 0; i < len; ++i) { putchar(digits[data[i] >> 4]); putchar(digits[data[i] & 15]); }
}
static void snapshot(const sds s) {
    if (!s) { puts("E null"); return; }
    printf("O %d %zu %zu %zu %zu ", s[-1] & SDS_TYPE_MASK, sdslen(s), sdsalloc(s), sdsavail(s), sdsAllocSize(s));
    hex((unsigned char *)s, sdslen(s) + 1);
}
static void snapshot_line(const sds s) { snapshot(s); putchar('\n'); }
static char *token(char **cursor) {
    char *start = *cursor, *end;
    while (**cursor && **cursor != ' ' && **cursor != '|') (*cursor)++;
    end = *cursor;
    if (end[0]) { end[0] = 0; *cursor = end + 1; } else *cursor = end;
    return start;
}
static int number(const char *text) { return (int)strtol(text, NULL, 10); }

static void operations(char *line) {
    sds value = NULL;
    char *command = token(&line);
    if (strcmp(command, "new")) { puts("E command"); return; }
    size_t len; unsigned char *data = decode(token(&line), &len);
    if (!data) { puts("E hex"); return; }
    value = sdsnewlen(data, len); free(data);
    while (*line) {
        command = token(&line);
        if (!strcmp(command, "cat") || !strcmp(command, "copy") || !strcmp(command, "trim") || !strcmp(command, "map")) {
            unsigned char *arg = decode(token(&line), &len);
            if (!strcmp(command, "cat")) value = sdscatlen(value, arg, len);
            else if (!strcmp(command, "copy")) value = sdscpylen(value, (char *)arg, len);
            else if (!strcmp(command, "trim")) value = sdstrim(value, (char *)arg);
            else {
                unsigned char *to = decode(token(&line), &len);
                value = sdsmapchars(value, (char *)arg, (char *)to, len); free(to);
            }
            free(arg);
        } else if (!strcmp(command, "make")) value = sdsMakeRoomFor(value, number(token(&line)));
        else if (!strcmp(command, "grow")) value = sdsgrowzero(value, number(token(&line)));
        else if (!strcmp(command, "incr")) {
            int increment = number(token(&line)), oldlen = (int)sdslen(value), i;
            for (i = 0; i < increment; ++i) value[oldlen + i] = 'x';
            sdsIncrLen(value, increment);
        } else if (!strcmp(command, "range")) {
            int start = number(token(&line)), end = number(token(&line)); sdsrange(value, start, end);
        } else if (!strcmp(command, "compact")) value = sdsRemoveFreeSpace(value);
        else if (!strcmp(command, "clear")) sdsclear(value);
        else if (!strcmp(command, "update")) sdsupdatelen(value);
        else if (!strcmp(command, "lower")) sdstolower(value);
        else if (!strcmp(command, "upper")) sdstoupper(value);
        else { puts("E command"); sdsfree(value); return; }
        if (*line == '|') line++;
    }
    snapshot_line(value); sdsfree(value);
}
static void split(char *line) {
    size_t len, seplen; unsigned char *input = decode(token(&line), &len), *sep = decode(token(&line), &seplen);
    int count = 0, i; sds *tokens = sdssplitlen((char *)input, (int)len, (char *)sep, (int)seplen, &count);
    if (!tokens) puts("E split");
    else {
        printf("S %d", count);
        for (i = 0; i < count; ++i) { putchar('|'); snapshot(tokens[i]); }
        putchar('\n');
    }
    sdsfreesplitres(tokens, count); free(input); free(sep);
}
static void args(char *line) {
    size_t len; unsigned char *input = decode(token(&line), &len); int count, i; sds *tokens = sdssplitargs((char *)input, &count);
    if (!tokens) puts("E args");
    else {
        printf("S %d", count);
        for (i = 0; i < count; ++i) { putchar('|'); snapshot(tokens[i]); }
        putchar('\n');
    }
    sdsfreesplitres(tokens, count); free(input);
}
static void repr(char *line) {
    size_t len; unsigned char *input = decode(token(&line), &len); sds value = sdscatrepr(sdsempty(), (char *)input, len);
    snapshot_line(value); sdsfree(value); free(input);
}
static void format(const char *kind) {
    sds value = sdsnew("--");
    if (!strcmp(kind, "fmt-signed")) value = sdscatfmt(value, "Hello %s World %I,%I--", "Hi!", LLONG_MIN, LLONG_MAX);
    else if (!strcmp(kind, "fmt-unsigned")) value = sdscatfmt(value, "%u,%U--", UINT_MAX, ULLONG_MAX);
    else if (!strcmp(kind, "fmt-unknown")) value = sdscatfmt(value, "%q%i%%%d", 99, 100);
    else value = sdscatprintf(value, "%d", 123);
    snapshot_line(value); sdsfree(value);
}
int main(int argc, char **argv) {
    char *line = NULL; size_t cap = 0; ssize_t got;
    (void)argv;
    if (argc != 2) return 2;
    setvbuf(stdout, NULL, _IOLBF, 0);
    while ((got = getline(&line, &cap, stdin)) >= 0) {
        char *operation;
        while (got > 0 && (line[got - 1] == '\n' || line[got - 1] == '\r')) line[--got] = 0;
        char *original = line;
        operation = token(&line);
        if (!strcmp(operation, "ops")) operations(line);
        else if (!strcmp(operation, "split")) split(line);
        else if (!strcmp(operation, "args")) args(line);
        else if (!strcmp(operation, "repr")) repr(line);
        else if (!strncmp(operation, "fmt", 3) || !strcmp(operation, "printf")) format(operation);
        else puts("E command");
        free(original);
        line = NULL;
    }
    free(line); return ferror(stdin) ? 3 : 0;
}
