// The assembler and the encoder of tools/camera.c.
#include <assert.h>
#define main camera_main
#include "../tools/camera.c"
#undef main
#include <sys/wait.h>
#include <unistd.h>

static const char *const SOURCE = "build/test-camera.a51";

static void write_source(const char *text) {
    FILE *f = fopen(SOURCE, "w");
    assert(f && fputs(text, f) >= 0 && !fclose(f));
}

// Assembling ends the program at the first mistake, so each runs in a process of its own.
static bool refused(const char *text) {
    write_source(text);
    fflush(stdout);
    pid_t child = fork();
    if (!child) {
        assert(freopen("/dev/null", "w", stderr));
        assemble(SOURCE);
        _exit(0);
    }
    int status;
    assert(child > 0 && waitpid(child, &status, 0) == child && WIFEXITED(status));
    return WEXITSTATUS(status) == 1;
}

static void test_mistakes(void) {
    assert(!refused("NOP\n"));
    assert(refused("first: NOP\nFIRST: RET\n"));            // two labels of one name
    assert(refused("ORG 0C7FCh\nACALL 0C800h\n"));          // the next instruction is in the page before
    assert(refused("near: NOP\nORG 100h\nSJMP near\n"));    // too far
    assert(refused("LJMP nowhere\n") && refused("MOV A, #100h\n"));
    assert(refused("MOV @R2, A\n") && refused("SETB 31h.0\n") && refused("MOV A, 12q\n"));
    assert(refused("MOV A\n") && refused("FROB A\n"));
}

static void test_instructions(void) {
    write_source("VALUE EQU 1234h\n"
                 "    ORG 0C800h\n"
                 "top: MOV 30h, 31h   ; the source comes first in the code\n"
                 "    MOV A, ACC\n"
                 "    SETB ACC.7\n"
                 "    CLR C\n"
                 "    MOV C, 20h.3\n"
                 "    CJNE A, #0Ah, top\n"
                 "    ACALL top\n"
                 "    AJMP far\n"
                 "    LJMP VALUE\n"
                 "    MOV DPTR, #VALUE - 4\n"
                 "    MOV @R1, #LOW(VALUE)\n"
                 "    DJNZ R5, $\n"
                 "    DB 1, 0xff, HIGH(VALUE + 100h)\n"
                 "    DW top\n"
                 "far: RET\n");
    static const uint8_t expected[] = {
        0x85, 0x31, 0x30, 0xe5, 0xe0, 0xd2, 0xe7, 0xc3, 0xa2, 0x03, 0xb4, 0x0a, 0xf3, // the jump is -13
        0x11, 0x00, 0x01, 0x20, 0x02, 0x12, 0x34, 0x90, 0x12, 0x30, 0x77, 0x34, 0xdd, 0xfe,
        0x01, 0xff, 0x13, 0xc8, 0x00, 0x22};
    assemble(SOURCE);
    assert(lowest == 0xc800 && highest + 1 - lowest == sizeof expected);
    assert(!memcmp(memory + 0xc800, expected, sizeof expected));
}

// Decodes as the sensor does: the key stream from the seed, then the checksum over the body.
static void test_encoding(void) {
    static uint8_t body[BODY], upload[UPLOAD], decoded[UPLOAD];
    for (unsigned i = 0; i < BODY; ++i)
        body[i] = i * 7 ^ i >> 5;
    encode(body, upload);
    uint32_t key = upload[0] << 8 | upload[1], sum = 0;
    for (unsigned i = 2; i < UPLOAD; ++i) {
        key = (key ^ 0xc1) << 1;
        key = (key & 0x10000 ? key + 0xe1 : key) & 0xffff;
        decoded[i - 2] = upload[i] ^ (key & 255);
    }
    assert(!memcmp(decoded, body, BODY));
    for (unsigned i = 0; i < BODY; ++i) {
        sum = (sum + body[i]) & 0xffff;
        sum = (sum ^ 0xd8) << 1;
        sum = (sum & 0x10000 ? sum + 0xe5 : sum) & 0xffff;
    }
    assert((decoded[BODY] << 8 | decoded[BODY + 1]) == (int)(sum ^ 0xbeef));
}

int main(void) {
    test_mistakes();
    test_encoding();
    test_instructions();
    (void)camera_main;
    remove(SOURCE);
    puts("Camera program: instructions, mistakes and encoding passed");
}
