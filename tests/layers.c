// The layout on the core, compiled for the PC: every cell of the layer table in layout/README.md, CPI
// per layer, the PC program's keys, the lights, the counters, live data and pictures. The firmware
// repository's tests/play.h presses the buttons.
#include "play.h"
#include "../layout/features.h"
#include <math.h>
#include <stdlib.h>

// What camera.S embeds on the mouse. The simulated sensor only looks at the program's ID.
const uint8_t camera_program[4094] = {10};

enum { BOTH = BACK | FORWARD };
enum { CTRL = 1, SHIFT = 2, ALT = 4, WIN = 8 };
enum { S = 0x16, T = 0x17, W = 0x1a, ESC = 0x29, F4 = 0x3d, PAGE_UP = 0x4b, PAGE_DOWN = 0x4e, DOWN = 0x51, F13 = 0x68 };
enum { PLAY = 0xcd, LOUDER = 0xe9, QUIETER = 0xea };
enum { NONE, TABS, WINDOWS, BLUE, GAME }; // layers

// Opcodes 19 and 20, layout/README.md.
typedef struct {
    unsigned saved, cpi, slow_cpi, layer, cpi_now, app;
} State;

static State state(void) {
    uint8_t r[64];
    assert(SIM_ASK(r, 19, 0));
    return (State){r[8], (r[9] + 1) * 50, (r[10] + 1) * 50, r[11], (r[12] + 1) * 50, r[13]};
}

static void set_cpis(unsigned normal, unsigned slow) {
    uint8_t r[64];
    assert(SIM_ASK(r, 19, 2, normal / 50 - 1, slow / 50 - 1));
}

static void app_runs(uint8_t seconds) {
    uint8_t r[64];
    assert(SIM_ASK(r, 20, seconds));
}

static void set_wheel(uint8_t tau, uint8_t boost, uint8_t start, uint8_t full, uint8_t inertia, uint8_t period) {
    uint8_t r[64];
    assert(SIM_ASK(r, 18, 2, tau, boost, start, full, inertia, period));
}

// No layer, 1600 and 400 CPI, no PC program, nothing held.
static void fresh(void) {
    set_cpis(1600, 400);
    app_runs(0);
    if (state().layer == GAME)
        sim_hold(UNDER, 20), sim_hold(0, 20);
    sim_hold(0, 60);
    sim_clear();
}

#define SEEN(...) seen((const uint8_t[]){__VA_ARGS__}, sizeof((const uint8_t[]){__VA_ARGS__}))
// Exactly these button bytes went out since sim_clear().
static bool seen(const uint8_t *masks, unsigned count) {
    uint32_t bits = 0;
    while (count--)
        bits |= 1u << masks[count];
    return sent_by_mouse.seen == bits;
}

#define CHECK_PRESS(held, button, ...) \
    do { \
        sim_clear(), sim_press(held, button), sim_hold(0, 20); \
        CHECK_TAPS(__VA_ARGS__); \
        assert(SEEN(0)); /* no click leaks */ \
    } while (0)

static void check_roll(int line, uint8_t held, int notches, uint32_t expected) {
    uint32_t taps[16];
    unsigned n = abs(notches);
    for (unsigned i = 0; i < n; ++i)
        taps[i] = expected;
    sim_clear(), sim_roll(held, notches), sim_hold(0, 40);
    sim_check_taps(line, taps, n);
    assert(!sent_by_mouse.wheel && SEEN(0));
}
#define CHECK_ROLL(held, notches, expected) check_roll(__LINE__, held, notches, expected)

static void test_every_shortcut(void) {
    fresh();
    CHECK_PRESS(BACK, LEFT, KEY_TAP(CTRL, T));
    CHECK_PRESS(BACK, RIGHT, KEY_TAP(CTRL, W));
    CHECK_PRESS(BACK, MIDDLE, KEY_TAP(CTRL | SHIFT, T));
    CHECK_PRESS(FORWARD, LEFT);
    CHECK_PRESS(FORWARD, RIGHT, KEY_TAP(ALT, F4));
    CHECK_PRESS(FORWARD, MIDDLE, KEY_TAP(WIN, DOWN));
    CHECK_PRESS(BOTH, MIDDLE, MEDIA_TAP(PLAY));
    static const uint8_t layers[] = {0, BACK, FORWARD, BOTH};
    for (unsigned i = 0; i < 4; ++i)
        CHECK_PRESS(layers[i], DPI, KEY_TAP(WIN | SHIFT, S));
    CHECK_ROLL(BACK, 2, KEY_TAP(CTRL, PAGE_UP));
    CHECK_ROLL(BACK, -3, KEY_TAP(CTRL, PAGE_DOWN));
    CHECK_ROLL(FORWARD, 2, KEY_TAP(ALT | SHIFT, ESC));
    CHECK_ROLL(FORWARD, -2, KEY_TAP(ALT, ESC));
    CHECK_ROLL(BOTH, 3, MEDIA_TAP(LOUDER));
    CHECK_ROLL(BOTH, -2, MEDIA_TAP(QUIETER));
    fresh(); // two notches in one tick, as when the filter takes a wrong one back
    sim_hold(BACK, 20), sim_tick_with(BACK, -2, false), sim_hold(BACK, 20), sim_hold(0, 20);
    CHECK_TAPS(KEY_TAP(CTRL, PAGE_DOWN), KEY_TAP(CTRL, PAGE_DOWN));
    assert(!sent_by_mouse.wheel);
}

static void test_window_layer_with_the_program(void) {
    fresh();
    app_runs(5);
    assert(state().app);
    CHECK_PRESS(FORWARD, LEFT, F13, F13 + 5);
    CHECK_PRESS(FORWARD, RIGHT, F13 + 1);
    CHECK_PRESS(FORWARD, MIDDLE, F13 + 2);
    CHECK_PRESS(BACK, RIGHT, KEY_TAP(CTRL, W));
    CHECK_PRESS(0, DPI, KEY_TAP(WIN | SHIFT, S));
    CHECK_ROLL(FORWARD, 2, F13 + 3);
    CHECK_ROLL(FORWARD, -3, F13 + 4);
    CHECK_ROLL(BOTH, 1, MEDIA_TAP(LOUDER));
    // A drag goes on until the left button is up, whatever the layer button does.
    sim_clear();
    sim_hold(FORWARD, 20), sim_hold(FORWARD | LEFT, 20), sim_hold(LEFT, 50);
    CHECK_TAPS(F13);
    sim_hold(0, 20);
    CHECK_TAPS(F13, F13 + 5);
    assert(SEEN(0));
    sim_hold(0, 5200); // the program is gone: back to the plain shortcuts
    assert(!state().app);
    CHECK_PRESS(FORWARD, RIGHT, KEY_TAP(ALT, F4));
    CHECK_ROLL(FORWARD, -1, KEY_TAP(ALT, ESC));
}

static void test_plain_buttons(void) {
    static const uint8_t sides[] = {BACK, FORWARD, BOTH};
    fresh(); // the side buttons alone do nothing
    for (unsigned i = 0; i < 3; ++i)
        sim_hold(sides[i], 20), sim_hold(0, 20), sim_hold(sides[i], 800), sim_hold(0, 20);
    assert(SEEN(0) && !sent_by_mouse.count);
    fresh(); // without a layer the mouse is plain
    sim_press(0, LEFT), sim_press(0, RIGHT), sim_press(0, MIDDLE), sim_roll(0, 4);
    assert(SEEN(0, 1, 2, 4) && sent_by_mouse.wheel == 4 && !sent_by_mouse.count);
}

static void test_both_side_buttons(void) {
    fresh();
    for (unsigned k = 0; k < 4; ++k) {
        uint8_t first = k & 1 ? BACK : FORWARD, released = k & 2 ? BACK : FORWARD;
        sim_clear();
        sim_hold(first, 20), sim_hold(BOTH, 20);
        assert(state().layer == BLUE && state().cpi_now == 400);
        sim_press(BOTH, LEFT), sim_press(BOTH, RIGHT); // plain clicks
        sim_hold(BOTH & ~released, 20);
        assert(state().layer == BLUE); // until both are up
        sim_hold(0, 20);
        assert(state().layer == NONE && state().cpi_now == 1600);
        assert(SEEN(0, 1, 2));
        CHECK_TAPS();
    }
}

static void test_order_of_presses(void) {
    fresh(); // a button keeps the meaning it had when it was pressed: a layer does not break a drag
    sim_hold(LEFT, 20), sim_hold(LEFT | BACK, 20);
    assert(sent_by_mouse.last == 1 && !sent_by_mouse.count);
    sim_hold(0, 20), sim_clear();
    sim_hold(BACK, 20), sim_hold(BACK | RIGHT, 20), sim_hold(RIGHT, 20), sim_hold(0, 20); // the layer ends first
    CHECK_TAPS(KEY_TAP(CTRL, W));
    assert(SEEN(0));
    fresh(); // two switches in the same tick
    sim_hold(BACK | RIGHT, 20), sim_hold(0, 20);
    CHECK_TAPS(KEY_TAP(CTRL, W));
    app_runs(5);
    sim_clear(), sim_hold(FORWARD | LEFT, 20), sim_hold(0, 20);
    CHECK_TAPS(F13, F13 + 5);
    assert(SEEN(0));
    fresh(); // holding a button does not repeat it
    sim_hold(BACK, 20), sim_hold(BACK | RIGHT, 3000), sim_hold(0, 20);
    CHECK_TAPS(KEY_TAP(CTRL, W));
    fresh(); // modifiers go first and last
    sim_press(BACK, MIDDLE);
    static const uint8_t steps[][2] = {{CTRL | SHIFT, 0}, {CTRL | SHIFT, T}, {0, 0}};
    assert(sent_by_mouse.count == 3);
    for (unsigned i = 0; i < 3; ++i)
        assert(!memcmp(sent_by_mouse.keys[i].data + 1, steps[i], 2));
}

static void test_queue(void) {
    uint32_t taps[16];
    for (unsigned i = 0; i < 16; ++i)
        taps[i] = KEY_TAP(CTRL, PAGE_DOWN);
    fresh(); // fast notches wait for the PC
    sim_hold(BACK, 20);
    for (unsigned i = 0; i < 8; ++i)
        sim_tick_with(BACK, -1, false);
    assert(sim_keys_busy());
    for (unsigned i = 0; i < 50; ++i)
        sim_tick_with(BACK, 0, true);
    sim_hold(0, 60);
    sim_check_taps(__LINE__, taps, 8);
    assert(!sim_keys_busy());
    fresh();
    sim_hold(BACK, 20);
    for (unsigned i = 0; i < 100; ++i) // more than the queue holds
        sim_tick_with(BACK, -1, true);
    sim_hold(0, 100);
    sim_check_taps(__LINE__, taps, 16);
    for (unsigned ticks = 1; ticks < 7; ++ticks) { // a reset in the middle of a shortcut releases all
        fresh();
        sim_hold(BACK, 20), sim_hold(BACK | RIGHT, ticks);
        sim_layers_reset();
        sim_hold(BACK | RIGHT, 20), sim_hold(0, 20);
        uint32_t got[4];
        assert(sim_taps(got, 4) <= 1 && SEEN(0));
    }
}

static void test_game_layer(void) {
    static const uint8_t buttons[][2] = {{LEFT, 1}, {RIGHT, 2}, {MIDDLE, 4}, {BACK, 8}, {FORWARD, 16}};
    fresh();
    set_wheel(30, 20, 55, 140, 30, 4);
    sim_hold(UNDER, 300), sim_hold(0, 20); // holding it longer changes nothing
    assert(state().layer == GAME && state().cpi_now == 1600);
    for (unsigned i = 0; i < 5; ++i) {
        sim_clear(), sim_press(0, buttons[i][0]);
        assert(SEEN(0, buttons[i][1]) && !sent_by_mouse.last);
    }
    sim_clear(), sim_hold(BOTH | LEFT, 20);
    assert(sent_by_mouse.last == 25 && !sent_by_mouse.count);
    sim_hold(0, 20), sim_roll(0, 3);
    assert(sent_by_mouse.wheel == 3);
    static const int notches[] = {1, 1, 0, -1, 0}; // each is one plain notch at once
    for (unsigned i = 0; i < 5; ++i)
        assert(sim_smooth(notches[i]) == 120 * notches[i]);
    static const unsigned steps[] = {2000, 3000, 400, 800, 1200, 1600, 2000};
    for (unsigned i = 0; i < 7; ++i) {
        sim_press(0, DPI);
        assert(state().cpi_now == steps[i]);
    }
    assert(!sent_by_mouse.count);
    sim_press(0, UNDER);
    assert(state().layer == NONE && state().cpi_now == 1600 && state().cpi == 1600); // untouched
    sim_press(0, UNDER);
    assert(state().cpi_now == 2000); // the game layer remembers its own
    sim_press(0, UNDER);

    fresh(); // a side button held while the game layer switches
    sim_hold(BACK, 20), sim_hold(BACK | UNDER, 20), sim_hold(BACK, 20), sim_hold(0, 20);
    sim_hold(BACK, 20);
    assert(sent_by_mouse.last == 8);
    sim_hold(BACK | UNDER, 20), sim_hold(BACK, 20);
    assert(state().layer == NONE && !sent_by_mouse.last);
    sim_hold(0, 20), sim_hold(BACK, 20);
    assert(state().layer == TABS);
}

static void test_settings(void) {
    uint8_t r[64];
    fresh();
    sim_erase_settings();
    assert(state().saved == 0);
    set_wheel(30, 20, 55, 140, 0, 4);
    set_cpis(2350, 250);
    assert(SIM_ASK(r, 19, 1) && r[8] == 1);
    set_cpis(2350, 300);
    assert(state().saved == 2);
    sim_restart_settings();
    assert(state().cpi == 2350 && state().slow_cpi == 250 && state().cpi_now == 2350);

    fresh(); // every save goes to the other of two pages
    for (uint8_t boost = 20; boost <= 80; boost += 30) {
        set_wheel(20, boost, 30, 70, 25, 4);
        assert(SIM_ASK(r, 19, 1) && r[8] == 1);
        set_wheel(0, 0, 45, 90, 0, 1);
        assert(sim_restart_settings() == 31); // the CPI code of 1600
        assert(SIM_ASK(r, 18, 0) && !memcmp(r + 13, (uint8_t[]){20, boost, 30, 70, 25, 4}, 6));
    }
    sim_break_settings(); // the newest copy is damaged: the one before it is used
    sim_restart_settings();
    assert(SIM_ASK(r, 18, 0) && r[14] == 50);
}

// ---------- lights ----------

typedef uint8_t Shown[39]; // 12 pixels of 3 colors, then the indicator

static void show(Shown out, uint8_t held, unsigned frames) {
    while (frames--)
        sim_tick_with(held, 0, false), sim_frame(out);
}

static int top(const uint8_t *pixel) {
    return pixel[0] > pixel[1] ? (pixel[0] > pixel[2] ? pixel[0] : pixel[2]) : pixel[1] > pixel[2] ? pixel[1] : pixel[2];
}

static int whiteness(const uint8_t *pixel) {
    int least = pixel[0] < pixel[1] ? pixel[0] : pixel[1];
    return least < pixel[2] ? least : pixel[2];
}

static int brightness(const Shown s) {
    int sum = 0;
    for (unsigned i = 3; i < 36; ++i)
        sum += s[i];
    return sum;
}

static int change(const Shown a, const Shown b) {
    int sum = 0;
    for (unsigned i = 3; i < 36; ++i)
        sum += abs(a[i] - b[i]);
    return sum;
}

static void test_dpi_light(void) {
    static const unsigned cpis[] = {400, 800, 1200, 1600, 2000, 3000};
    Shown steps[6], between, slow;
    fresh();
    for (unsigned i = 0; i < 6; ++i) {
        set_cpis(cpis[i], 400), show(steps[i], 0, 40);
        for (unsigned k = 0; k < i; ++k)
            assert(memcmp(steps[i], steps[k], 3));
    }
    assert(steps[0][2] > steps[0][0] && steps[5][0] > steps[5][2]); // cold when slow, hot when fast
    set_cpis(1000, 400), show(between, 0, 40);
    for (unsigned c = 0; c < 3; ++c) {
        int a = steps[1][c], b = steps[2][c];
        assert(between[c] >= (a < b ? a : b) - 4 && between[c] <= (a > b ? a : b) + 4);
    }
    set_cpis(1600, 400), show(slow, BOTH, 40);
    assert(!memcmp(slow, steps[0], 3)); // the slow pointer shows its own
    sim_hold(0, 20);
}

static void test_layer_colors(void) {
    static const uint8_t layers[][2] = {{BACK, 1}, {FORWARD, 0}, {BOTH, 2}}; // green, red, blue
    Shown s;
    fresh();
    for (unsigned k = 0; k < 3; ++k) {
        uint8_t held = layers[k][0], color = layers[k][1];
        int peak = -1, way = 0, most = 0, least = 255;
        show(s, held, 20);
        for (unsigned f = 20; f < 60; ++f) {
            show(s, held, 1);
            for (unsigned i = 1; i < 12 && f >= 40; ++i)
                assert(top(s + 3 * i) == s[3 * i + color]);
            int now = 0; // the brightest of the first three moves one way: the stripes travel
            for (int i = 1; i < 3; ++i)
                if (s[3 * (i + 1) + color] > s[3 * (now + 1) + color])
                    now = i;
            if (peak >= 0 && now != peak) {
                assert(!way || way == (now - peak + 3) % 3);
                way = (now - peak + 3) % 3;
            }
            peak = now;
        }
        assert(way);
        for (unsigned i = 1; i < 12; ++i) {
            int v = s[3 * i + color];
            most = v > most ? v : most, least = v < least ? v : least;
        }
        assert(most > 2 * least);
        show(s, 0, 40);
    }
    sim_press(0, UNDER);
    show(s, 0, 60);
    for (unsigned i = 1; i < 12; ++i) // pink
        assert(s[3 * i] <= 100 || (s[3 * i] > s[3 * i + 2] && s[3 * i + 2] > s[3 * i + 1]));
    sim_press(0, UNDER);
}

static void test_drops(void) {
    static const uint8_t drops[][2] = {{LEFT, 10}, {RIGHT, 0}, {MIDDLE, 5}}; // a click's place on the strip
    Shown s;
    fresh();
    for (unsigned k = 0; k < 3; ++k) {
        int start = drops[k][1], at = 0, most = 0;
        show(s, BACK, 60), show(s, BACK | drops[k][0], 3);
        for (int i = 0; i < 11; ++i)
            if (whiteness(s + 3 * (i + 1)) > most)
                most = whiteness(s + 3 * (i + 1)), at = i;
        assert(abs(at - start) <= 1 && most > 80);
        show(s, BACK | drops[k][0], 8);
        for (int i = most = 0; i < 11; ++i)
            most = whiteness(s + 3 * (i + 1)) > most ? whiteness(s + 3 * (i + 1)) : most;
        assert(whiteness(s + 3 * (start + 1)) < most); // it has moved on
        show(s, BACK, 60);
        for (int i = 1; i < 12; ++i)
            assert(!whiteness(s + 3 * i));
        show(s, 0, 40);
    }
}

static void test_rainbow(void) {
    Shown a, b;
    fresh();
    show(a, 0, 60), show(b, 0, 10);
    int drift = change(a, b);
    sim_tick_with(0, 1, false), show(a, 0, 10); // the wheel pushes it
    assert(drift && change(a, b) > 3 * drift);
    show(a, 0, 60);
    int bright = brightness(a);
    for (unsigned i = 0; i < 2400; ++i) // 24 s of rest, ten ticks each
        sim_frame(a);
    assert(brightness(a) < bright / 2);
    sim_tick_with(LEFT, 0, false), sim_tick_with(LEFT, 0, false), show(a, 0, 30);
    assert(brightness(a) > bright * .7);
}

// ---------- counters and live data ----------

typedef struct {
    uint32_t tag, distance_um, flips, changes;
    uint16_t used[5][USES], on[5];
} Counters;

static Counters counters(uint32_t tag) {
    uint8_t uses[64], more[64];
    Counters c;
    assert(sim_ask(22, NULL, 0, uses) && SIM_ASK(more, 23, tag, tag >> 8, tag >> 16, tag >> 24));
    for (unsigned i = 0; i < 5 * USES; ++i)
        c.used[i / USES][i % USES] = sim_u16(uses + 4 + 2 * i);
    for (unsigned i = 0; i < 5; ++i)
        c.on[i] = sim_u16(more + 8 + 2 * i);
    c.tag = sim_u32(more + 4), c.distance_um = sim_u32(more + 20);
    c.flips = sim_u32(more + 24), c.changes = sim_u32(more + 28);
    return c;
}

// What was counted since: expected has the same shape.
static void check_used(const Counters *before, uint16_t expected[5][USES]) {
    Counters now = counters(0);
    for (unsigned i = 0; i < 5 * USES; ++i)
        assert((uint16_t)(now.used[i / USES][i % USES] - before->used[i / USES][i % USES]) == expected[i / USES][i % USES]);
}

static void test_counters(void) {
    uint8_t r[64];
    fresh();
    Counters before = counters(0);
    sim_press(0, LEFT), sim_press(0, LEFT), sim_press(0, DPI), sim_roll(0, -3);
    sim_press(BACK, RIGHT), sim_roll(BACK, 2), sim_hold(0, 20);
    sim_press(0, UNDER), sim_press(0, LEFT), sim_press(0, UNDER);
    check_used(&before, (uint16_t[5][USES]){[NONE] = {[USE_LEFT] = 2, [USE_DPI] = 1, [USE_DOWN] = 3},
                                            [TABS] = {[USE_RIGHT] = 1, [USE_UP] = 2},
                                            [GAME] = {[USE_LEFT] = 1}});
    Counters after = counters(0);
    assert(after.on[TABS] - before.on[TABS] == 1 && after.on[GAME] - before.on[GAME] == 1);
    assert(after.on[WINDOWS] == before.on[WINDOWS] && after.on[BLUE] == before.on[BLUE]);

    fresh(); // what happens while the PC tests the mouse does not count
    before = counters(0);
    assert(SIM_ASK(r, 18, 6, LEFT, 60)), sim_press(0, LEFT);
    assert(SIM_ASK(r, 18, 3, 3, 20)), sim_roll(0, 3), sim_press(0, UNDER), sim_press(0, UNDER);
    sim_hold(0, 500);
    assert(!memcmp(counters(0).on, before.on, sizeof before.on));
    sim_press(0, LEFT);
    check_used(&before, (uint16_t[5][USES]){[NONE] = {[USE_LEFT] = 1}});

    counters(0x12345678); // the tag stays until power is lost
    assert(counters(0).tag == 0x12345678 && counters(0xfedcba98).tag == 0x12345678 && counters(0).tag == 0xfedcba98);

    before = counters(0); // noise of a contact
    assert(SIM_ASK(r, 18, 0));
    uint8_t pins = r[19] & 3;
    for (unsigned k = 0; k < 20; ++k)
        sim_wheel_pins(pins ^ (k & 1)), sim_wheel_sample(0);
    sim_wheel_pins(pins), sim_wheel_sample(0);
    after = counters(0);
    assert(after.flips - before.flips == 20 && after.changes == before.changes);
}

static void test_distance(void) {
    static const unsigned cpis[] = {400, 1600, 3000};
    fresh();
    srand(4);
    for (unsigned k = 0; k < 3; ++k) {
        unsigned cpi = cpis[k];
        double length = 0;
        sim_set_cpi(cpi / 50 - 1);
        uint32_t start = counters(0).distance_um;
        for (unsigned i = 0; i < 5000; ++i) {
            int x = rand() % 81 - 40, y = rand() % 7 - 3;
            sim_motion(x, y);
            length += hypot(x, y);
        }
        assert(fabs((counters(0).distance_um - start) / (length * 25400 / cpi) - 1) < .01);
        start = counters(0).distance_um;
        for (unsigned i = 0; i < cpi; ++i) // an inch, one count at a time
            sim_motion(1, 0);
        assert(fabs(counters(0).distance_um - start - 25400.) < 30);
    }
    sim_set_cpi(31);
}

static void test_live_data(void) {
    uint8_t p[64];
    unsigned packets = 0, records = 0;
    fresh();
    while (sim_poll_in(p))
        ;
    assert(SIM_ASK(p, 16, 1));
    for (int x = 1; x < 13; ++x)
        sim_motion(x, 0);
    for (; sim_poll_in(p); ++packets) {
        assert(!memcmp(p, "PLY\x90", 4));
        assert(p[10] == 60 && p[11] == 120 && p[12] == 20 && !p[15]); // sum, maximum, minimum, none dropped
        for (unsigned i = 0; i < p[14]; ++i, ++records) {
            const uint8_t *r = p + 16 + 8 * i;
            assert((int16_t)sim_u16(r) == (int)records + 1 && r[4] == 90 && !r[5] && r[6] == 1 && r[7] == 0x47);
        }
    }
    assert(packets == 2 && records == 12);
    for (unsigned i = 0; i < 1200; ++i)
        sim_tick(); // it ends by itself
    while (sim_poll_in(p))
        ;
    for (unsigned i = 0; i < 20; ++i)
        sim_tick();
    assert(!sim_poll_in(p));
}

// ---------- pictures ----------

// Renews the video, starts it with start, ends it with 0 seconds. Whether it runs.
static bool video(uint8_t seconds, bool start) {
    uint8_t r[64];
    assert(SIM_ASK(r, 21, seconds, start));
    return r[8];
}

// Runs this many ticks and returns how many whole pictures came, numbered from first, all as the
// simulated sensor sends them.
static unsigned drain(unsigned ticks, unsigned first) {
    static uint8_t picture[24 * 54];
    static unsigned parts;
    uint8_t p[64];
    unsigned count = 0;
    for (parts = 0; ticks--;) {
        sim_tick_with(0, 0, false);
        while (sim_poll_in(p)) {
            if (memcmp(p, "PLY\x95", 4))
                continue;
            if (p[4] != parts) {
                assert(first == 0 || !parts); // a caller that does not number them starts in the middle
                parts = 0;
                continue;
            }
            memcpy(picture + 54 * parts, p + 7, 54);
            if (++parts < 24)
                continue;
            parts = 0;
            assert(!first || sim_u16(p + 5) == first + count);
            for (unsigned i = 0; i < sizeof picture; ++i)
                assert(picture[i] == ((0x50 + i % 15) & 0x7f));
            ++count;
        }
    }
    return count;
}

static unsigned cpi_now(void) {
    uint8_t b[64];
    sim_get(b, 64);
    return sim_u16(b + 60);
}

static void test_video(void) {
    static const uint8_t buttons[] = {LEFT, RIGHT, MIDDLE, BACK, FORWARD, DPI, UNDER};
    fresh();
    unsigned starts = sim_sensor_inits();
    assert(!video(2, false)); // a renewal starts nothing
    assert(video(1, true) && sim_spi_fast());
    assert(drain(900, 1) > 10);
    assert(video(1, false) && drain(900, 0));
    drain(200, 0); // not renewed: it ends
    assert(!drain(200, 0) && !video(2, false) && !sim_spi_fast());
    assert(sim_sensor_inits() > starts + 1 && cpi_now() == 1600); // tracking is back
    for (unsigned i = 0; i < sizeof buttons; ++i) { // any button ends it and does nothing else
        assert(video(5, true) && drain(400, 1));
        sim_clear(), sim_hold(buttons[i], 50);
        assert(!video(5, false) && state().layer == NONE && cpi_now() == 1600);
        sim_hold(0, 50);
        assert(SEEN(0) && !sent_by_mouse.count);
        sim_press(0, LEFT); // the next click counts again
        assert(SEEN(0, 1));
    }
    assert(video(5, true) && drain(300, 1) && !video(0, false) && !sim_spi_fast()); // the PC ends it
}

int main(void) {
    sim_start();
    test_every_shortcut();
    test_window_layer_with_the_program();
    test_plain_buttons();
    test_both_side_buttons();
    test_order_of_presses();
    test_queue();
    test_game_layer();
    test_settings();
    puts("Layers: every shortcut, the PC program's keys, the game layer and settings passed");
    test_dpi_light();
    test_layer_colors();
    test_drops();
    test_rainbow();
    puts("Lights passed");
    test_counters();
    test_distance();
    test_live_data();
    test_video();
    puts("Counters, distance, live data and pictures passed");
}
