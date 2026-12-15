// The owner's layout. Holding Back is for tabs, Forward for windows, both for volume and a slow
// pointer. The underside button switches the game layer on and off. Without a layer the side
// buttons do nothing. Shortcuts are single taps: holding a button never repeats it, so one press
// cannot close ten tabs. README.md has the whole table.
#include "layout.h"
#include "features.h"

enum { CTRL = MOD_CTRL, SHIFT = MOD_SHIFT, ALT = MOD_ALT, WIN = MOD_GUI };
enum { KEY_S = 0x16, KEY_T = 0x17, KEY_W = 0x1a, KEY_ESC = 0x29, KEY_F4 = 0x3d, KEY_PAGE_UP = 0x4b,
       KEY_PAGE_DOWN = 0x4e, KEY_DOWN = 0x51, KEY_F13 = 0x68 };
enum { PLAY_PAUSE = 0xcd, VOLUME_UP = 0xe9, VOLUME_DOWN = 0xea };
enum { NORMAL, NOTHING, KEY, MEDIA };
typedef struct {
    uint8_t kind, mods, code;
} Action;

// The app on the PC does better window switching than any shortcut. While it runs, the window
// layer sends F13 to F17 in the order of the inputs, and F18 when the left button goes up.
static const Action actions[][INPUTS] = {
    [LAYER_TABS] = {[IN_LEFT] = {KEY, CTRL, KEY_T}, // new, close, reopen
                    [IN_RIGHT] = {KEY, CTRL, KEY_W},
                    [IN_MIDDLE] = {KEY, CTRL | SHIFT, KEY_T},
                    [IN_WHEEL_UP] = {KEY, CTRL, KEY_PAGE_UP}, // by position in every program
                    [IN_WHEEL_DOWN] = {KEY, CTRL, KEY_PAGE_DOWN}},
    [LAYER_WINDOWS] = {[IN_LEFT] = {NOTHING, 0, 0}, // without the app
                       [IN_RIGHT] = {KEY, ALT, KEY_F4},
                       [IN_MIDDLE] = {KEY, WIN, KEY_DOWN},
                       [IN_WHEEL_UP] = {KEY, ALT | SHIFT, KEY_ESC}, // only windows that are open
                       [IN_WHEEL_DOWN] = {KEY, ALT, KEY_ESC}},
    [LAYER_BOTH] = {[IN_LEFT] = {NORMAL, 0, 0}, // for precise dragging
                    [IN_RIGHT] = {NORMAL, 0, 0},
                    [IN_MIDDLE] = {MEDIA, 0, PLAY_PAUSE},
                    [IN_WHEEL_UP] = {MEDIA, 0, VOLUME_UP},
                    [IN_WHEEL_DOWN] = {MEDIA, 0, VOLUME_DOWN}},
};

static uint8_t layer;
static bool game;
static uint8_t captured; // held switches whose press did not go out as a mouse button
static bool dragging;    // the app was told that the left button went down
static uint32_t app_until;

uint8_t layer_now(void) {
    return layer;
}

// ---- CPI. Codes: (code + 1) * 50. The game layer starts with the normal CPI and keeps its own
// choice. Both other values are saved in flash. ----
static struct {
    uint8_t normal, slow;
} chosen = {31, 7};
static uint8_t game_cpi;
static bool game_chosen;

// The six DPI steps, from cold and slow to hot and fast.
static const struct {
    uint8_t code;
    RGB color;
} steps[] = {{7, {0, 40, 255}},   {15, {0, 200, 255}}, {23, {0, 255, 40}},  // 400, 800, 1200
             {31, {255, 190, 0}}, {39, {255, 70, 0}},  {59, {255, 0, 60}}}; // 1600, 2000, 3000
enum { STEPS = sizeof steps / sizeof *steps };

// Values between two steps get a color between theirs.
RGB cpi_color(uint8_t code) {
    unsigned i = 0;
    while (i < STEPS && steps[i].code < code)
        ++i;
    if (i == STEPS)
        return steps[STEPS - 1].color;
    if (!i || steps[i].code == code)
        return steps[i].color;
    unsigned from = steps[i - 1].code;
    return mix_colors(steps[i - 1].color, steps[i].color, (code - from) * 256u / (steps[i].code - from));
}

static uint8_t layer_cpi(void) {
    return layer == LAYER_BOTH                  ? chosen.slow
           : layer == LAYER_GAME && game_chosen ? game_cpi
                                                : chosen.normal;
}

static void next_game_cpi(void) {
    uint8_t now = layer_cpi();
    unsigned i = 0;
    while (i < STEPS && steps[i].code <= now)
        ++i;
    game_cpi = steps[i % STEPS].code;
    game_chosen = true;
    cpi_set(layer_cpi());
    glow_flash(cpi_color(game_cpi));
}

void layout_init(void) {
    typeof(chosen) saved;
    if (settings_load(&saved, sizeof saved) && saved.normal < 240 && saved.slow && saved.slow < 240)
        chosen = saved;
    cpi_set(layer_cpi());
}

// The app renews this while it runs. Without it the window layer uses Windows' own shortcuts.
static bool app_running(void) {
    return (int32_t)(app_until - ticks) > 0;
}

// Opcode 19. Byte 4: 0 reads, 1 saves, 2 sets the normal CPI from byte 5 and the slow one from
// byte 6. Opcode 20: the PC program runs for at least byte 4 more seconds. Both reply from byte 8:
// saved (0 no, 1 yes, 2 changed since), normal CPI, slow CPI, layer, CPI in use, program running.
bool on_packet(uint8_t r[64]) {
    if (features_packet(r))
        return true;
    if (r[0] != 'P' || r[1] != 'L' || r[2] != 'Y' || (r[3] != 19 && r[3] != 20))
        return false;
    for (unsigned i = 8; i < 64; ++i)
        r[i] = 0;
    if (r[3] == 20) {
        app_until = ticks + r[4] * 1000u;
    } else if (r[3] != 19) {
        return false;
    } else if (r[4] == 1) {
        if (!settings_save(&chosen, sizeof chosen))
            return false;
    } else if (r[4] == 2) {
        if (r[5] >= 240 || !r[6] || r[6] >= 240)
            return false;
        chosen.normal = r[5];
        chosen.slow = r[6];
        cpi_set(layer_cpi());
    } else if (r[4]) {
        return false;
    }
    r[8] = settings_state(&chosen, sizeof chosen);
    r[9] = chosen.normal, r[10] = chosen.slow, r[11] = layer, r[12] = cpi, r[13] = app_running();
    send_packet(r);
    return true;
}

// ---- Layers ----

// A press or one notch. True if it became something other than a mouse button or scrolling.
static bool act(unsigned input) {
    if (layer == LAYER_NONE || layer == LAYER_GAME)
        return false;
    Action a = actions[layer][input];
    if (layer == LAYER_WINDOWS && app_running()) {
        a = (Action){KEY, 0, KEY_F13 + input};
        dragging |= input == IN_LEFT;
    }
    if (a.kind == KEY)
        tap_key(a.mods, a.code);
    else if (a.kind == MEDIA)
        tap_media(a.code);
    return a.kind != NORMAL;
}

static void update_layer(void) {
    const uint8_t back = BIT(SW_BACK), forward = BIT(SW_FORWARD);
    uint8_t sides = switches_held() & ~captured & (back | forward);
    uint8_t next = game                                                      ? LAYER_GAME
                   : sides == (back | forward) || (sides && layer == LAYER_BOTH) ? LAYER_BOTH
                   : sides == back                                           ? LAYER_TABS
                   : sides == forward                                        ? LAYER_WINDOWS
                                                                             : LAYER_NONE;
    if (next == layer)
        return;
    layer = next;
    stats_mode(layer);
    wheel_stop(); // a scroll that is still running out would meet the first shortcut's Ctrl
    wheel_plain(layer == LAYER_GAME); // games count reports, so each notch is one plain one
    cpi_set(layer_cpi());
}

bool on_button(uint8_t button, bool pressed) {
    if (pressed)
        count_press(button);
    uint8_t bit = BIT(button), held = switches_held();
    captured &= held;
    if (pressed && button == SW_LIGHTING) {
        game = !game;
        captured |= held; // what is held now does nothing more until it is released
        cancel_held(held);
    }
    update_layer();
    if (!pressed) {
        if (button == SW_LEFT && dragging) {
            tap_key(0, KEY_F13 + INPUTS);
            dragging = false;
        }
        return true;
    }
    switch (button) {
    case SW_LEFT:
    case SW_RIGHT:
    case SW_MIDDLE: // the same order as IN_LEFT, IN_RIGHT, IN_MIDDLE
        glow_press(button);
        if (!act(button))
            return false;
        captured |= bit;
        return true;
    case SW_BACK:
    case SW_FORWARD:
        return !game; // USB buttons 4 and 5 in the game layer, layers otherwise
    case SW_DPI:
        if (game)
            next_game_cpi();
        else
            tap_key(WIN | SHIFT, KEY_S); // select an area for a screenshot
        return true;
    default:
        return true;
    }
}

void on_motion(Sample *s) {
    count_notches(s->wheel);
    if (s->x || s->y || s->wheel || switches_held())
        glow_touch(ticks);
    int8_t direction = s->wheel > 0 ? 1 : -1;
    for (int8_t left = s->wheel; left; left -= direction) {
        glow_turn(direction);
        if (act(direction > 0 ? IN_WHEEL_UP : IN_WHEEL_DOWN))
            s->wheel -= direction;
    }
}

// After suspend or a bus reset the core keeps held switches silent until they are released.
void on_suspend(bool sleeping) {
    if (!sleeping)
        return;
    features_suspend();
    captured = 0;
    dragging = false;
    update_layer();
}
