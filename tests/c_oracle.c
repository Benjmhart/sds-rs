#define _POSIX_C_SOURCE 200809L
#include "sds.h"

#include <inttypes.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int hex_digit(char c) {
    return c >= '0' && c <= '9' ? c - '0'
         : c >= 'a' && c <= 'f' ? c - 'a' + 10
         : c >= 'A' && c <= 'F' ? c - 'A' + 10
         : -1;
}

static unsigned char *decode(const char *text, size_t *length) {
    size_t digits = strlen(text), i;
    unsigned char *out;
    if (!strcmp(text, "-")) digits = 0;
    if (digits % 2) return NULL;
    *length = digits / 2;
    out = (unsigned char *)malloc(*length + 1);
    if (!out) return NULL;
    for (i = 0; i < *length; ++i) {
        int hi = hex_digit(text[i * 2]), lo = hex_digit(text[i * 2 + 1]);
        if (hi < 0 || lo < 0) {
            free(out);
            return NULL;
        }
        out[i] = (unsigned char)((hi << 4) | lo);
    }
    out[*length] = 0;
    return out;
}

static void hex(const unsigned char *data, size_t len) {
    static const char digits[] = "0123456789abcdef";
    size_t i;
    if (!len) {
        putchar('-');
        return;
    }
    for (i = 0; i < len; ++i) {
        putchar(digits[data[i] >> 4]);
        putchar(digits[data[i] & 15]);
    }
}

static void snapshot(const sds s) {
    if (!s) {
        puts("E null");
        return;
    }
    printf("O %d %zu %zu %zu %zu ", s[-1] & SDS_TYPE_MASK, sdslen(s), sdsalloc(s), sdsavail(s), sdsAllocSize(s));
    hex((unsigned char *)s, sdslen(s) + 1);
}

static void snapshot_line(const sds s) {
    snapshot(s);
    putchar('\n');
}

static char *token(char **cursor) {
    char *start = *cursor, *end;
    while (**cursor && **cursor != ' ' && **cursor != '|') (*cursor)++;
    end = *cursor;
    if (end[0]) {
        end[0] = 0;
        *cursor = end + 1;
    } else {
        *cursor = end;
    }
    return start;
}

static int number(const char *text) { return (int)strtol(text, NULL, 10); }
static size_t parse_size(const char *text) { return (size_t)strtoull(text, NULL, 10); }
static long long parse_ll(const char *text) { return strtoll(text, NULL, 10); }
static unsigned long long parse_ull(const char *text) { return strtoull(text, NULL, 10); }

typedef struct {
    char tag;
    unsigned char *bytes;
    size_t len;
    sds sds_val;
    long long i_val;
    unsigned long long u_val;
} DynArg;

static int parse_fmt_arg(char **line, DynArg *out) {
    char *tag = token(line);
    char *val = token(line);
    memset(out, 0, sizeof(*out));
    if (!tag[0] || tag[1]) return 0;
    out->tag = tag[0];
    switch (out->tag) {
    case 's':
        out->bytes = decode(val, &out->len);
        return out->bytes != NULL;
    case 'S':
        out->bytes = decode(val, &out->len);
        if (!out->bytes) return 0;
        out->sds_val = sdsnewlen(out->bytes, out->len);
        return out->sds_val != NULL;
    case 'i':
    case 'I':
    case 'd':
        out->i_val = parse_ll(val);
        return 1;
    case 'u':
    case 'U':
    case 'c':
        out->u_val = parse_ull(val);
        return 1;
    default:
        return 0;
    }
}

static void free_fmt_arg(DynArg *arg) {
    if (arg->sds_val) sdsfree(arg->sds_val);
    free(arg->bytes);
    arg->sds_val = NULL;
    arg->bytes = NULL;
}

static char norm_printf_tag(char tag) {
    if (tag == 'i') return 'd';
    return tag;
}

static int apply_fmt1(sds *value, const char *fmt, const DynArg *a) {
    switch (a->tag) {
    case 's': *value = sdscatfmt(*value, fmt, (char *)a->bytes); return 1;
    case 'S': *value = sdscatfmt(*value, fmt, a->sds_val); return 1;
    case 'i': *value = sdscatfmt(*value, fmt, (int)a->i_val); return 1;
    case 'I': *value = sdscatfmt(*value, fmt, a->i_val); return 1;
    case 'u': *value = sdscatfmt(*value, fmt, (unsigned int)a->u_val); return 1;
    case 'U': *value = sdscatfmt(*value, fmt, a->u_val); return 1;
    default: return 0;
    }
}

#define FMT2_CASE(T1, E1, A2, FMT) \
    switch ((A2)->tag) { \
    case 's': *value = sdscatfmt(*value, FMT, (E1), (char *)(A2)->bytes); return 1; \
    case 'S': *value = sdscatfmt(*value, FMT, (E1), (A2)->sds_val); return 1; \
    case 'i': *value = sdscatfmt(*value, FMT, (E1), (int)(A2)->i_val); return 1; \
    case 'I': *value = sdscatfmt(*value, FMT, (E1), (A2)->i_val); return 1; \
    case 'u': *value = sdscatfmt(*value, FMT, (E1), (unsigned int)(A2)->u_val); return 1; \
    case 'U': *value = sdscatfmt(*value, FMT, (E1), (A2)->u_val); return 1; \
    default: return 0; \
    }

static int apply_fmt2(sds *value, const char *fmt, const DynArg *a, const DynArg *b) {
    switch (a->tag) {
    case 's': FMT2_CASE('s', (char *)a->bytes, b, fmt);
    case 'S': FMT2_CASE('S', a->sds_val, b, fmt);
    case 'i': FMT2_CASE('i', (int)a->i_val, b, fmt);
    case 'I': FMT2_CASE('I', a->i_val, b, fmt);
    case 'u': FMT2_CASE('u', (unsigned int)a->u_val, b, fmt);
    case 'U': FMT2_CASE('U', a->u_val, b, fmt);
    default: return 0;
    }
}

static int apply_fmt3(sds *value, const char *fmt, const DynArg *a, const DynArg *b, const DynArg *c) {
    if (a->tag == 's' && b->tag == 'I' && c->tag == 'S') {
        *value = sdscatfmt(*value, fmt, (char *)a->bytes, b->i_val, c->sds_val);
        return 1;
    }
    if (a->tag == 'i' && b->tag == 'u' && c->tag == 'U') {
        *value = sdscatfmt(*value, fmt, (int)a->i_val, (unsigned int)b->u_val, c->u_val);
        return 1;
    }
    if (a->tag == 'S' && b->tag == 's' && c->tag == 'i') {
        *value = sdscatfmt(*value, fmt, a->sds_val, (char *)b->bytes, (int)c->i_val);
        return 1;
    }
    if (a->tag == 'I' && b->tag == 'U' && c->tag == 's') {
        *value = sdscatfmt(*value, fmt, a->i_val, b->u_val, (char *)c->bytes);
        return 1;
    }
    if (a->tag == 's' && b->tag == 'I' && c->tag == 'I') {
        *value = sdscatfmt(*value, fmt, (char *)a->bytes, b->i_val, c->i_val);
        return 1;
    }
    if (a->tag == 's' && b->tag == 'i' && c->tag == 'u') {
        *value = sdscatfmt(*value, fmt, (char *)a->bytes, (int)b->i_val, (unsigned int)c->u_val);
        return 1;
    }
    if (a->tag == 'S' && b->tag == 'S' && c->tag == 'S') {
        *value = sdscatfmt(*value, fmt, a->sds_val, b->sds_val, c->sds_val);
        return 1;
    }
    if (a->tag == 's' && b->tag == 's' && c->tag == 's') {
        *value = sdscatfmt(*value, fmt, (char *)a->bytes, (char *)b->bytes, (char *)c->bytes);
        return 1;
    }
    if (a->tag == 'i' && b->tag == 'i' && c->tag == 'i') {
        *value = sdscatfmt(*value, fmt, (int)a->i_val, (int)b->i_val, (int)c->i_val);
        return 1;
    }
    if (a->tag == 'I' && b->tag == 'I' && c->tag == 'I') {
        *value = sdscatfmt(*value, fmt, a->i_val, b->i_val, c->i_val);
        return 1;
    }
    if (a->tag == 'u' && b->tag == 'u' && c->tag == 'u') {
        *value = sdscatfmt(*value, fmt, (unsigned int)a->u_val, (unsigned int)b->u_val, (unsigned int)c->u_val);
        return 1;
    }
    if (a->tag == 'U' && b->tag == 'U' && c->tag == 'U') {
        *value = sdscatfmt(*value, fmt, a->u_val, b->u_val, c->u_val);
        return 1;
    }
    return 0;
}

static int apply_printf1(sds *value, const char *fmt, const DynArg *a) {
    switch (norm_printf_tag(a->tag)) {
    case 'd': *value = sdscatprintf(*value, fmt, (int)a->i_val); return 1;
    case 'u': *value = sdscatprintf(*value, fmt, (unsigned int)a->u_val); return 1;
    case 's': *value = sdscatprintf(*value, fmt, (char *)a->bytes); return 1;
    case 'c': *value = sdscatprintf(*value, fmt, (int)(unsigned char)a->u_val); return 1;
    default: return 0;
    }
}

#define PRINTF2_CASE(E1, A2, FMT) \
    switch (norm_printf_tag((A2)->tag)) { \
    case 'd': *value = sdscatprintf(*value, FMT, (E1), (int)(A2)->i_val); return 1; \
    case 'u': *value = sdscatprintf(*value, FMT, (E1), (unsigned int)(A2)->u_val); return 1; \
    case 's': *value = sdscatprintf(*value, FMT, (E1), (char *)(A2)->bytes); return 1; \
    case 'c': *value = sdscatprintf(*value, FMT, (E1), (int)(unsigned char)(A2)->u_val); return 1; \
    default: return 0; \
    }

static int apply_printf2(sds *value, const char *fmt, const DynArg *a, const DynArg *b) {
    switch (norm_printf_tag(a->tag)) {
    case 'd': PRINTF2_CASE((int)a->i_val, b, fmt);
    case 'u': PRINTF2_CASE((unsigned int)a->u_val, b, fmt);
    case 's': PRINTF2_CASE((char *)a->bytes, b, fmt);
    case 'c': PRINTF2_CASE((int)(unsigned char)a->u_val, b, fmt);
    default: return 0;
    }
}

static void operations(char *line) {
    sds value = NULL;
    char *command = token(&line);
    size_t len;
    if (!strcmp(command, "new")) {
        unsigned char *data = decode(token(&line), &len);
        if (!data) { puts("E hex"); return; }
        value = sdsnewlen(data, len);
        free(data);
    } else if (!strcmp(command, "newc")) {
        unsigned char *data = decode(token(&line), &len);
        if (!data) { puts("E hex"); return; }
        value = sdsnew((char *)data);
        free(data);
    } else if (!strcmp(command, "empty")) {
        value = sdsempty();
    } else if (!strcmp(command, "fromll")) {
        value = sdsfromlonglong(parse_ll(token(&line)));
    } else {
        puts("E command");
        return;
    }

    while (*line) {
        command = token(&line);
        if (!strcmp(command, "cat") || !strcmp(command, "catc") || !strcmp(command, "catsds") ||
            !strcmp(command, "copy") || !strcmp(command, "copyc") || !strcmp(command, "trim") ||
            !strcmp(command, "map") || !strcmp(command, "spare") || !strcmp(command, "repr")) {
            unsigned char *arg = decode(token(&line), &len);
            if (!arg) { puts("E hex"); sdsfree(value); return; }
            if (!strcmp(command, "cat")) {
                value = sdscatlen(value, arg, len);
            } else if (!strcmp(command, "catc")) {
                value = sdscat(value, (char *)arg);
            } else if (!strcmp(command, "catsds")) {
                sds t = sdsnewlen(arg, len);
                value = sdscatsds(value, t);
                sdsfree(t);
            } else if (!strcmp(command, "copy")) {
                value = sdscpylen(value, (char *)arg, len);
            } else if (!strcmp(command, "copyc")) {
                value = sdscpy(value, (char *)arg);
            } else if (!strcmp(command, "trim")) {
                value = sdstrim(value, (char *)arg);
            } else if (!strcmp(command, "spare")) {
                memcpy(value + sdslen(value), arg, len);
            } else if (!strcmp(command, "repr")) {
                value = sdscatrepr(value, (char *)arg, len);
            } else {
                size_t to_len;
                unsigned char *to = decode(token(&line), &to_len);
                if (!to || to_len != len) {
                    free(to);
                    free(arg);
                    puts("E map");
                    sdsfree(value);
                    return;
                }
                value = sdsmapchars(value, (char *)arg, (char *)to, len);
                free(to);
            }
            free(arg);
        } else if (!strcmp(command, "dup")) {
            sds d = sdsdup(value);
            sdsfree(value);
            value = d;
        } else if (!strcmp(command, "make")) {
            value = sdsMakeRoomFor(value, parse_size(token(&line)));
        } else if (!strcmp(command, "grow")) {
            value = sdsgrowzero(value, parse_size(token(&line)));
        } else if (!strcmp(command, "incr")) {
            int increment = number(token(&line));
            int oldlen = (int)sdslen(value), i;
            for (i = 0; i < increment; ++i) value[oldlen + i] = 'x';
            sdsIncrLen(value, increment);
        } else if (!strcmp(command, "range")) {
            int start = number(token(&line)), end = number(token(&line));
            sdsrange(value, start, end);
        } else if (!strcmp(command, "compact")) {
            value = sdsRemoveFreeSpace(value);
        } else if (!strcmp(command, "clear")) {
            sdsclear(value);
        } else if (!strcmp(command, "update")) {
            sdsupdatelen(value);
        } else if (!strcmp(command, "lower")) {
            sdstolower(value);
        } else if (!strcmp(command, "upper")) {
            sdstoupper(value);
        } else if (!strcmp(command, "fmt0")) {
            unsigned char *fmt = decode(token(&line), &len);
            if (!fmt) { puts("E hex"); sdsfree(value); return; }
            value = sdscatfmt(value, (char *)fmt);
            free(fmt);
        } else if (!strcmp(command, "fmt1")) {
            unsigned char *fmt = decode(token(&line), &len);
            DynArg a1;
            if (!fmt || !parse_fmt_arg(&line, &a1)) {
                free(fmt);
                puts("E args");
                sdsfree(value);
                return;
            }
            if (!apply_fmt1(&value, (char *)fmt, &a1)) {
                free_fmt_arg(&a1);
                free(fmt);
                puts("E args");
                sdsfree(value);
                return;
            }
            free_fmt_arg(&a1);
            free(fmt);
        } else if (!strcmp(command, "fmt2")) {
            unsigned char *fmt = decode(token(&line), &len);
            DynArg a1, a2;
            memset(&a1, 0, sizeof(a1));
            memset(&a2, 0, sizeof(a2));
            if (!fmt || !parse_fmt_arg(&line, &a1) || !parse_fmt_arg(&line, &a2) ||
                !apply_fmt2(&value, (char *)fmt, &a1, &a2)) {
                free_fmt_arg(&a1);
                free_fmt_arg(&a2);
                free(fmt);
                puts("E args");
                sdsfree(value);
                return;
            }
            free_fmt_arg(&a1);
            free_fmt_arg(&a2);
            free(fmt);
        } else if (!strcmp(command, "fmt3")) {
            unsigned char *fmt = decode(token(&line), &len);
            DynArg a1, a2, a3;
            memset(&a1, 0, sizeof(a1));
            memset(&a2, 0, sizeof(a2));
            memset(&a3, 0, sizeof(a3));
            if (!fmt || !parse_fmt_arg(&line, &a1) || !parse_fmt_arg(&line, &a2) ||
                !parse_fmt_arg(&line, &a3) || !apply_fmt3(&value, (char *)fmt, &a1, &a2, &a3)) {
                free_fmt_arg(&a1);
                free_fmt_arg(&a2);
                free_fmt_arg(&a3);
                free(fmt);
                puts("E args");
                sdsfree(value);
                return;
            }
            free_fmt_arg(&a1);
            free_fmt_arg(&a2);
            free_fmt_arg(&a3);
            free(fmt);
        } else if (!strcmp(command, "printf0")) {
            unsigned char *fmt = decode(token(&line), &len);
            if (!fmt) { puts("E hex"); sdsfree(value); return; }
            value = sdscatprintf(value, (char *)fmt);
            free(fmt);
        } else if (!strcmp(command, "printf1")) {
            unsigned char *fmt = decode(token(&line), &len);
            DynArg a1;
            if (!fmt || !parse_fmt_arg(&line, &a1) || !apply_printf1(&value, (char *)fmt, &a1)) {
                free_fmt_arg(&a1);
                free(fmt);
                puts("E args");
                sdsfree(value);
                return;
            }
            free_fmt_arg(&a1);
            free(fmt);
        } else if (!strcmp(command, "printf2")) {
            unsigned char *fmt = decode(token(&line), &len);
            DynArg a1, a2;
            memset(&a1, 0, sizeof(a1));
            memset(&a2, 0, sizeof(a2));
            if (!fmt || !parse_fmt_arg(&line, &a1) || !parse_fmt_arg(&line, &a2) ||
                !apply_printf2(&value, (char *)fmt, &a1, &a2)) {
                free_fmt_arg(&a1);
                free_fmt_arg(&a2);
                free(fmt);
                puts("E args");
                sdsfree(value);
                return;
            }
            free_fmt_arg(&a1);
            free_fmt_arg(&a2);
            free(fmt);
        } else {
            puts("E command");
            sdsfree(value);
            return;
        }
        if (*line == '|') line++;
    }
    snapshot_line(value);
    sdsfree(value);
}

static void split(char *line) {
    size_t len, seplen;
    unsigned char *input = decode(token(&line), &len), *sep = decode(token(&line), &seplen);
    int count = 0, i;
    sds *tokens = sdssplitlen((char *)input, (int)len, (char *)sep, (int)seplen, &count);
    if (!tokens) {
        puts("E split");
    } else {
        printf("S %d", count);
        for (i = 0; i < count; ++i) {
            putchar('|');
            snapshot(tokens[i]);
        }
        putchar('\n');
    }
    sdsfreesplitres(tokens, count);
    free(input);
    free(sep);
}

static void args(char *line) {
    size_t len;
    unsigned char *input = decode(token(&line), &len);
    int count, i;
    sds *tokens = sdssplitargs((char *)input, &count);
    if (!tokens) {
        puts("E args");
    } else {
        printf("S %d", count);
        for (i = 0; i < count; ++i) {
            putchar('|');
            snapshot(tokens[i]);
        }
        putchar('\n');
    }
    sdsfreesplitres(tokens, count);
    free(input);
}

static void repr(char *line) {
    size_t len;
    unsigned char *input = decode(token(&line), &len);
    sds value = sdscatrepr(sdsempty(), (char *)input, len);
    snapshot_line(value);
    sdsfree(value);
    free(input);
}

static void compare_cmd(char *line) {
    size_t l1, l2;
    unsigned char *a = decode(token(&line), &l1);
    unsigned char *b = decode(token(&line), &l2);
    if (!a || !b) {
        free(a);
        free(b);
        puts("E hex");
        return;
    }
    sds sa = sdsnewlen(a, l1);
    sds sb = sdsnewlen(b, l2);
    int cmp = sdscmp(sa, sb);
    int sign = cmp < 0 ? -1 : cmp > 0 ? 1 : 0;
    printf("C %d\n", sign);
    sdsfree(sa);
    sdsfree(sb);
    free(a);
    free(b);
}

static void join_cmd(char *line) {
    size_t seplen;
    unsigned char *sep = decode(token(&line), &seplen);
    int count = number(token(&line)), i;
    char **argv = NULL;
    if (!sep || count < 0) {
        free(sep);
        puts("E args");
        return;
    }
    if (count > 0) {
        argv = (char **)calloc((size_t)count, sizeof(char *));
        if (!argv) {
            free(sep);
            puts("E null");
            return;
        }
        for (i = 0; i < count; ++i) {
            size_t itemlen;
            argv[i] = (char *)decode(token(&line), &itemlen);
            if (!argv[i]) {
                int j;
                for (j = 0; j < i; ++j) free(argv[j]);
                free(argv);
                free(sep);
                puts("E hex");
                return;
            }
        }
    }
    sds result = sdsjoin(argv, count, (char *)sep);
    snapshot_line(result);
    sdsfree(result);
    for (i = 0; i < count; ++i) free(argv[i]);
    free(argv);
    free(sep);
}

static void joinsds_cmd(char *line) {
    size_t seplen;
    unsigned char *sep = decode(token(&line), &seplen);
    int count = number(token(&line)), i;
    sds *argv = NULL;
    if (!sep || count < 0) {
        free(sep);
        puts("E args");
        return;
    }
    if (count > 0) {
        argv = (sds *)calloc((size_t)count, sizeof(sds));
        if (!argv) {
            free(sep);
            puts("E null");
            return;
        }
        for (i = 0; i < count; ++i) {
            size_t itemlen;
            unsigned char *raw = decode(token(&line), &itemlen);
            if (!raw) {
                int j;
                for (j = 0; j < i; ++j) sdsfree(argv[j]);
                free(argv);
                free(sep);
                puts("E hex");
                return;
            }
            argv[i] = sdsnewlen(raw, itemlen);
            free(raw);
        }
    }
    sds result = sdsjoinsds(argv, count, (char *)sep, seplen);
    snapshot_line(result);
    sdsfree(result);
    for (i = 0; i < count; ++i) sdsfree(argv[i]);
    free(argv);
    free(sep);
}

static void format(const char *kind) {
    sds value = sdsnew("--");
    if (!strcmp(kind, "fmt-signed"))
        value = sdscatfmt(value, "Hello %s World %I,%I--", "Hi!", LLONG_MIN, LLONG_MAX);
    else if (!strcmp(kind, "fmt-unsigned"))
        value = sdscatfmt(value, "%u,%U--", UINT_MAX, ULLONG_MAX);
    else if (!strcmp(kind, "fmt-unknown"))
        value = sdscatfmt(value, "%q%i%%%d", 99, 100);
    else
        value = sdscatprintf(value, "%d", 123);
    snapshot_line(value);
    sdsfree(value);
}

int main(int argc, char **argv) {
    char *line = NULL;
    size_t cap = 0;
    ssize_t got;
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
        else if (!strcmp(operation, "cmp")) compare_cmd(line);
        else if (!strcmp(operation, "join")) join_cmd(line);
        else if (!strcmp(operation, "joinsds")) joinsds_cmd(line);
        else if (!strncmp(operation, "fmt", 3) || !strcmp(operation, "printf")) format(operation);
        else puts("E command");
        free(original);
        line = NULL;
        cap = 0;
    }
    free(line);
    return ferror(stdin) ? 3 : 0;
}
