// Builds the sensor program for the pictures: assembles layout/camera.a51 and encodes it the way the
// sensor takes its programs.
//
//   camera camera.a51 camera.bin
//
// The assembler knows the whole 8051 instruction set, with plain syntax: one statement per line,
// `label:` in front, `;` comments. ORG, DB, DW and `NAME EQU value`. Numbers: 12, 0x1f, 1fh.
// Values: names, $, + and -, HIGH() and LOW(), and bits such as ACC.7 or 20h.3.
#include <ctype.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>

// The sensor loads a program to 0xc006: 4,088 bytes, then a checksum. The upload has two seed bytes in
// front and two more behind.
enum { LOAD = 0xc006, BODY = 4088, UPLOAD = 4094, SEED = 0x020a };

// Opcodes. Rn stands for eight of them, R0 to R7, @Ri for two, and a11 for the eight that hold the
// upper bits of the address. #8 #16 dir bit rel a11 a16 take a value.
static const struct {
    uint8_t code;
    const char *name, *operands;
} TABLE[] = {
    {0x00, "NOP", ""},          {0x01, "AJMP", "a11"},       {0x02, "LJMP", "a16"},      {0x03, "RR", "A"},
    {0x04, "INC", "A"},         {0x05, "INC", "dir"},        {0x06, "INC", "@Ri"},       {0x08, "INC", "Rn"},
    {0x10, "JBC", "bit,rel"},   {0x11, "ACALL", "a11"},      {0x12, "LCALL", "a16"},     {0x13, "RRC", "A"},
    {0x14, "DEC", "A"},         {0x15, "DEC", "dir"},        {0x16, "DEC", "@Ri"},       {0x18, "DEC", "Rn"},
    {0x20, "JB", "bit,rel"},    {0x22, "RET", ""},           {0x23, "RL", "A"},          {0x24, "ADD", "A,#8"},
    {0x25, "ADD", "A,dir"},     {0x26, "ADD", "A,@Ri"},      {0x28, "ADD", "A,Rn"},      {0x30, "JNB", "bit,rel"},
    {0x32, "RETI", ""},         {0x33, "RLC", "A"},          {0x34, "ADDC", "A,#8"},     {0x35, "ADDC", "A,dir"},
    {0x36, "ADDC", "A,@Ri"},    {0x38, "ADDC", "A,Rn"},      {0x40, "JC", "rel"},        {0x42, "ORL", "dir,A"},
    {0x43, "ORL", "dir,#8"},    {0x44, "ORL", "A,#8"},       {0x45, "ORL", "A,dir"},     {0x46, "ORL", "A,@Ri"},
    {0x48, "ORL", "A,Rn"},      {0x50, "JNC", "rel"},        {0x52, "ANL", "dir,A"},     {0x53, "ANL", "dir,#8"},
    {0x54, "ANL", "A,#8"},      {0x55, "ANL", "A,dir"},      {0x56, "ANL", "A,@Ri"},     {0x58, "ANL", "A,Rn"},
    {0x60, "JZ", "rel"},        {0x62, "XRL", "dir,A"},      {0x63, "XRL", "dir,#8"},    {0x64, "XRL", "A,#8"},
    {0x65, "XRL", "A,dir"},     {0x66, "XRL", "A,@Ri"},      {0x68, "XRL", "A,Rn"},      {0x70, "JNZ", "rel"},
    {0x72, "ORL", "C,bit"},     {0x73, "JMP", "@A+DPTR"},    {0x74, "MOV", "A,#8"},      {0x75, "MOV", "dir,#8"},
    {0x76, "MOV", "@Ri,#8"},    {0x78, "MOV", "Rn,#8"},      {0x80, "SJMP", "rel"},      {0x82, "ANL", "C,bit"},
    {0x83, "MOVC", "A,@A+PC"},  {0x84, "DIV", "AB"},         {0x85, "MOV", "dir,dir"},   {0x86, "MOV", "dir,@Ri"},
    {0x88, "MOV", "dir,Rn"},    {0x90, "MOV", "DPTR,#16"},   {0x92, "MOV", "bit,C"},     {0x93, "MOVC", "A,@A+DPTR"},
    {0x94, "SUBB", "A,#8"},     {0x95, "SUBB", "A,dir"},     {0x96, "SUBB", "A,@Ri"},    {0x98, "SUBB", "A,Rn"},
    {0xa0, "ORL", "C,/bit"},    {0xa2, "MOV", "C,bit"},      {0xa3, "INC", "DPTR"},      {0xa4, "MUL", "AB"},
    {0xa6, "MOV", "@Ri,dir"},   {0xa8, "MOV", "Rn,dir"},     {0xb0, "ANL", "C,/bit"},    {0xb2, "CPL", "bit"},
    {0xb3, "CPL", "C"},         {0xb4, "CJNE", "A,#8,rel"},  {0xb5, "CJNE", "A,dir,rel"}, {0xb6, "CJNE", "@Ri,#8,rel"},
    {0xb8, "CJNE", "Rn,#8,rel"}, {0xc0, "PUSH", "dir"},      {0xc2, "CLR", "bit"},       {0xc3, "CLR", "C"},
    {0xc4, "SWAP", "A"},        {0xc5, "XCH", "A,dir"},      {0xc6, "XCH", "A,@Ri"},     {0xc8, "XCH", "A,Rn"},
    {0xd0, "POP", "dir"},       {0xd2, "SETB", "bit"},       {0xd3, "SETB", "C"},        {0xd4, "DA", "A"},
    {0xd5, "DJNZ", "dir,rel"},  {0xd6, "XCHD", "A,@Ri"},     {0xd8, "DJNZ", "Rn,rel"},   {0xe0, "MOVX", "A,@DPTR"},
    {0xe2, "MOVX", "A,@Ri"},    {0xe4, "CLR", "A"},          {0xe5, "MOV", "A,dir"},     {0xe6, "MOV", "A,@Ri"},
    {0xe8, "MOV", "A,Rn"},      {0xf0, "MOVX", "@DPTR,A"},   {0xf2, "MOVX", "@Ri,A"},    {0xf4, "CPL", "A"},
    {0xf5, "MOV", "dir,A"},     {0xf6, "MOV", "@Ri,A"},      {0xf8, "MOV", "Rn,A"},
};

static struct {
    char name[32];
    int value;
    bool label; // set in this pass already
} symbols[4096] = {
    // Registers, then bits that have names of their own.
    {"SP", 0x81, 0}, {"DPL", 0x82, 0}, {"DPH", 0x83, 0}, {"TCON", 0x88, 0}, {"IE", 0xa8, 0}, {"IP", 0xb8, 0},
    {"PSW", 0xd0, 0}, {"ACC", 0xe0, 0}, {"B", 0xf0, 0},
    {"IE0", 0x89, 0}, {"IE1", 0x8b, 0}, {"EA", 0xaf, 0}, {"CY", 0xd7, 0},
};
static unsigned symbol_count;

static const char *file;
static unsigned line;
static bool final; // the second pass, which knows every label
static int address;
static uint8_t memory[0x10000];
static int lowest = 0x10000, highest; // bytes written

_Noreturn static void fail(const char *format, ...) {
    va_list values;
    va_start(values, format);
    fprintf(stderr, "%s:%u: ", file, line);
    vfprintf(stderr, format, values);
    fputc('\n', stderr);
    exit(1);
}

static int find(const char *name) {
    for (unsigned i = 0; i < symbol_count; ++i)
        if (!strcasecmp(symbols[i].name, name))
            return i;
    return -1;
}

static void define(const char *name, int value, bool label) {
    int i = find(name);
    if (i < 0) {
        if (symbol_count == sizeof symbols / sizeof *symbols || strlen(name) >= sizeof symbols[0].name)
            fail("too many names, or too long: %s", name);
        i = symbol_count++;
        strcpy(symbols[i].name, name);
    } else if (label && symbols[i].label) {
        fail("%s is defined twice", name);
    }
    symbols[i].value = value;
    symbols[i].label = label;
}

static const char *at; // what is left of a value

static void skip(void) {
    while (isspace((unsigned char)*at))
        ++at;
}

static int value(void);

static int term(void) {
    skip();
    char word[32];
    unsigned n = 0;
    while (isalnum((unsigned char)at[n]) || at[n] == '_') {
        if (n + 1 == sizeof word)
            fail("too long: %s", at);
        word[n] = at[n], ++n;
    }
    word[n] = 0;
    int v = 0;
    if (*at == '$') {
        ++at;
        return address;
    }
    if (*at == '(') {
        ++at;
        v = value();
        if (*at++ != ')')
            fail("a ) is missing");
        return v;
    }
    if (!n)
        fail("a value is missing: %s", at);
    at += n;
    if (isdigit((unsigned char)*word)) {
        char *end;
        bool hex = tolower((unsigned char)word[n - 1]) == 'h';
        if (hex)
            word[n - 1] = 0;
        v = strtol(word, &end, hex || tolower((unsigned char)word[1]) == 'x' ? 16 : 10);
        if (*end)
            fail("not a number: %s", word);
    } else if (!strcasecmp(word, "HIGH") || !strcasecmp(word, "LOW")) {
        v = term();
        v = toupper((unsigned char)*word) == 'H' ? v >> 8 & 255 : v & 255;
    } else {
        int i = find(word);
        if (i < 0 && final)
            fail("unknown name %s", word);
        v = i < 0 ? address : symbols[i].value; // any value does in the first pass
    }
    if (*at == '.') { // a bit of a byte that has them
        int bit = at[1] - '0';
        at += 2;
        if (bit < 0 || bit > 7 || !((v >= 0x20 && v < 0x30) || (v >= 0x80 && v < 0x100 && v % 8 == 0)))
            fail("%s has no such bit", word);
        v = v < 0x80 ? (v - 0x20) * 8 + bit : v + bit;
    }
    return v;
}

static int value(void) {
    int v = term();
    for (skip(); *at == '+' || *at == '-'; skip()) {
        char sign = *at++;
        int next = term();
        v += sign == '+' ? next : -next;
    }
    return v;
}

static int whole_value(const char *text) {
    at = text;
    int v = value();
    if (*at)
        fail("what is this: %s", at);
    return v;
}

static void byte(int v) {
    if (v < -128 || v > 255)
        fail("%d does not fit in a byte", v);
    if (address < 0 || address > 0xffff)
        fail("outside the 64 KiB of code");
    if (final) {
        memory[address] = v;
        lowest = address < lowest ? address : lowest;
        highest = address > highest ? address : highest;
    }
    ++address;
}

static void word16(int v) {
    byte(v >> 8 & 255);
    byte(v & 255);
}

// Cuts at commas, which takes the text apart. Returns the number of parts, without spaces around them.
static unsigned split(char *text, char *parts[], unsigned room) {
    unsigned n = 0;
    for (char *next = text; next && n < room; ++n) {
        char *part = next;
        next = strchr(part, ',');
        if (next)
            *next++ = 0;
        while (isspace((unsigned char)*part))
            ++part;
        for (char *end = part + strlen(part); end > part && isspace((unsigned char)end[-1]);)
            *--end = 0;
        parts[n] = part;
    }
    return n == 1 && !*parts[0] ? 0 : n;
}

// Does this operand fit the pattern? For Rn and @Ri, *which gets the register.
static bool fits(const char *pattern, const char *text, int *which) {
    static const char *const fixed[] = {"A", "AB", "C", "DPTR", "@DPTR", "@A+DPTR", "@A+PC"};
    bool r = toupper((unsigned char)text[*text == '@']) == 'R' && text[1 + (*text == '@')] >= '0' &&
             text[1 + (*text == '@')] <= '7' && !text[2 + (*text == '@')];
    if (!strcmp(pattern, "Rn") || !strcmp(pattern, "@Ri")) {
        if (!r || (*text == '@') != (*pattern == '@') || (*pattern == '@' && text[2] > '1'))
            return false;
        *which = text[1 + (*text == '@')] - '0';
        return true;
    }
    for (unsigned i = 0; i < sizeof fixed / sizeof *fixed; ++i) {
        if (!strcmp(pattern, fixed[i]))
            return !strcasecmp(text, pattern);
        if (!strcasecmp(text, fixed[i]))
            return false;
    }
    if (*pattern == '#' || *pattern == '/')
        return *text == *pattern;
    return *text && !r && !strchr("#/@", *text);
}

static void instruction(const char *name, char *parts[], unsigned count) {
    for (unsigned i = 0; i < sizeof TABLE / sizeof *TABLE; ++i) {
        char patterns[32], *pattern[3];
        strcpy(patterns, TABLE[i].operands);
        int which = 0;
        bool match = !strcasecmp(name, TABLE[i].name) && split(patterns, pattern, 3) == count;
        for (unsigned k = 0; match && k < count; ++k)
            match = fits(pattern[k], parts[k], &which);
        if (!match)
            continue;
        int code = TABLE[i].code + which, values[3] = {0}, size = 1;
        for (unsigned k = 0; k < count; ++k) {
            const char *p = pattern[k];
            if (strcmp(p, "#16") && strcmp(p, "a16") && !strchr("#/dbra", *p))
                continue;
            values[k] = whole_value(parts[k] + (*p == '#' || *p == '/'));
            size += !strcmp(p, "#16") || !strcmp(p, "a16") ? 2 : 1;
        }
        int next = address + size;
        if (code == 0x85) { // the only one that has its source first
            int swap = values[0];
            values[0] = values[1], values[1] = swap;
        }
        if (!strcmp(TABLE[i].operands, "a11")) {
            if (final && (values[0] & 0xf800) != (next & 0xf800))
                fail("%04x is not in the same 2 KiB as the next instruction", values[0]);
            code |= (values[0] >> 8 & 7) << 5;
            values[0] &= 255;
        }
        byte(code);
        for (unsigned k = 0; k < count; ++k) {
            const char *p = pattern[k];
            if (!strcmp(p, "#16") || !strcmp(p, "a16")) {
                word16(values[k]);
            } else if (!strcmp(p, "rel")) {
                int distance = values[k] - next;
                if (final && (distance < -128 || distance > 127))
                    fail("%04x is too far for this jump", values[k]);
                byte(final ? distance & 255 : 0);
            } else if (strchr("#/dba", *p)) {
                byte(values[k]);
            }
        }
        return;
    }
    fail("no such instruction: %s", name);
}

static void statement(char *text) {
    char *comment = strchr(text, ';');
    if (comment)
        *comment = 0;
    for (;;) { // labels
        text += strspn(text, " \t\r\n");
        size_t n = strcspn(text, " \t\r\n:");
        if (text[n] != ':')
            break;
        text[n] = 0;
        define(text, address, true);
        text += n + 1;
    }
    char *rest = text + strcspn(text, " \t\r\n");
    if (*rest)
        *rest++ = 0;
    if (!*text)
        return;
    rest += strspn(rest, " \t\r\n");
    if (!strncasecmp(rest, "EQU", 3) && isspace((unsigned char)rest[3])) {
        define(text, whole_value(rest + 3), false);
        return;
    }
    char *parts[64];
    unsigned count = split(rest, parts, 64);
    if (!strcasecmp(text, "ORG") && count == 1) {
        address = whole_value(parts[0]);
    } else if (!strcasecmp(text, "DB") || !strcasecmp(text, "DW")) {
        for (unsigned i = 0; i < count; ++i)
            toupper((unsigned char)text[1]) == 'B' ? byte(whole_value(parts[i])) : word16(whole_value(parts[i]));
    } else {
        instruction(text, parts, count);
    }
}

static void assemble(const char *path) {
    file = path;
    while (symbols[symbol_count].name[0])
        ++symbol_count;
    for (int pass = 0; pass < 2; ++pass) {
        FILE *f = fopen(path, "r");
        if (!f)
            fail("cannot open it");
        final = pass, address = 0, line = 0;
        for (unsigned i = 0; i < symbol_count; ++i)
            symbols[i].label = false;
        for (char text[256]; fgets(text, sizeof text, f);) {
            ++line;
            if (!strchr(text, '\n') && !feof(f))
                fail("the line is too long");
            statement(text);
        }
        fclose(f);
    }
}

// The upload as the sensor decodes it: two seed bytes that start a key stream, the body and its
// checksum XORed with the stream, and the end of the stream. This is the encoding of the ADNS-9800
// that 8051enthusiast described, see https://8051enthusiast.github.io/2020/04/14/002-Sensor_Firmware.html
static void encode(const uint8_t body[BODY], uint8_t out[UPLOAD]) {
    uint32_t sum = 0, key = SEED;
    for (unsigned i = 0; i < BODY; ++i) {
        sum = ((sum + body[i]) & 0xffff) ^ 0xd8;
        sum = ((sum << 1) + (sum & 0x8000 ? 0xe5 : 0)) & 0xffff;
    }
    sum ^= 0xbeef;
    *out++ = key >> 8, *out++ = key & 255;
    for (unsigned i = 0; i < BODY + 2; ++i) {
        key ^= 0xc1;
        key = ((key << 1) + (key & 0x8000 ? 0xe1 : 0)) & 0xffff;
        *out++ = (i < BODY ? body[i] : i == BODY ? sum >> 8 : sum & 255) ^ (key & 255);
    }
    key ^= 0xbeef;
    *out++ = key >> 8, *out++ = key & 255;
}

int main(int count, char **names) {
    if (count != 3) {
        fprintf(stderr, "camera SOURCE.a51 OUTPUT.bin\n");
        return 2;
    }
    assemble(names[1]);
    if (lowest < LOAD || highest >= LOAD + BODY) {
        fprintf(stderr, "%s: the program must lie between %04x and %04x\n", names[1], LOAD, LOAD + BODY - 1);
        return 1;
    }
    uint8_t upload[UPLOAD];
    encode(memory + LOAD, upload);
    FILE *f = fopen(names[2], "wb");
    if (!f || fwrite(upload, 1, sizeof upload, f) != sizeof upload || fclose(f)) {
        perror(names[2]);
        return 1;
    }
    printf("%s: %u bytes, the program ends at %04x\n", names[2], UPLOAD, highest);
    return 0;
}
