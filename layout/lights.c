// Lights of the owner's layout. Pixel 0 is the DPI button. Pixels 1 to 11 run from the right end around the back to the
// left end. Without a layer a slow rainbow reacts to the wheel and to clicks. A layer shows moving
// stripes in two shades of its color.
#include "layout.h"

enum { FIRST = REAR_FIRST_PIXEL, LAST = REAR_LAST_PIXEL };
enum { CIRCLE = 3072, DROPS = 4, DROP_MS = 450, MS_PER_PIXEL = 34, IDLE_MS = 20000, IDLE_LEVEL = 64 };
static const RGB white = {255, 255, 255}, black = {0, 0, 0};
static const RGB layer_color[] = {
    [LAYER_TABS] = {0, 230, 40},
    [LAYER_WINDOWS] = {255, 10, 0},
    [LAYER_BOTH] = {0, 50, 255},
    [LAYER_GAME] = {255, 20, 110},
};

static struct {
    RGB color;
    uint8_t origin; // 0: never used
    uint32_t at;
} drops[DROPS];
static uint8_t next_drop;
static int32_t place, push; // of the pattern, 1/256 pixel, and what the wheel still adds to it
static uint32_t touched;

static void add_drop(uint8_t origin, RGB color) {
    drops[next_drop].origin = origin;
    drops[next_drop].color = color;
    drops[next_drop].at = ticks;
    next_drop = (next_drop + 1) % DROPS;
}

// A drop spreads from the side of the button: left end, right end, or the middle for the wheel.
void glow_press(unsigned input) {
    add_drop(input == IN_LEFT ? LAST : input == IN_RIGHT ? FIRST : LOGO_PIXEL, white);
}

void glow_flash(RGB color) {
    add_drop(LOGO_PIXEL, color);
}

// One notch moves the pattern by two pixels.
void glow_turn(int8_t direction) {
    push += 512 * direction;
    if (push > 2560 || push < -2560)
        push = 2560 * direction;
}

void glow_touch(uint32_t ms) {
    touched = ms;
}

static uint8_t blend(int from, int to, int part) {
    return from + ((to - from) * part >> 8);
}

RGB mix_colors(RGB a, RGB b, unsigned part) { // part 0..256
    return (RGB){blend(a.r, b.r, part), blend(a.g, b.g, part), blend(a.b, b.b, part)};
}

// Strength of a drop's ring at a pixel, 0..256.
static unsigned ring(unsigned drop, unsigned pixel, uint32_t ms) {
    uint32_t age = ms - drops[drop].at;
    if (!drops[drop].origin || age >= DROP_MS)
        return 0;
    int distance = (int)pixel - drops[drop].origin;
    int gap = (distance < 0 ? -distance : distance) * 256 - (int)(age * 256 / MS_PER_PIXEL);
    if (gap < 0)
        gap = -gap;
    return gap >= 384 ? 0 : (384 - gap) * (DROP_MS - age) * 2 / (3 * DROP_MS);
}

void draw_lights(RGB pixels[PIXELS], RGB *indicator, uint32_t ms) { // about 100 times a second
    (void)indicator;
    static uint8_t shown = LAYER_GAME; // the layer whose color is fading in or out
    static uint16_t visible, awake = 256; // 0..256
    static const int8_t drift[] = {3, 10, -10, 7, 4};
    uint8_t layer = layer_now();
    if (layer)
        shown = layer;
    visible = layer ? (visible > 216 ? 256 : visible + 40) : (visible < 24 ? 0 : visible - 24);
    bool idle = ms - touched > IDLE_MS;
    awake = idle ? (awake > IDLE_LEVEL ? awake - 1 : awake) : (awake > 240 ? 256 : awake + 16);
    int32_t step = push / 6 + (push > 0) - (push < 0);
    push -= step;
    place = (place + step + drift[layer]) % CIRCLE; // both patterns repeat after this much
    if (place < 0)
        place += CIRCLE;

    pixels[DPI_PIXEL] = diag.flags & 1 ? cpi_color(cpi) : black;
    for (unsigned i = FIRST; i <= LAST; ++i) {
        unsigned rings[DROPS], bump = 0;
        for (unsigned d = 0; d < DROPS; ++d)
            bump += rings[d] = ring(d, i, ms);
        // Passing rings shift the rainbow by up to a third of the color circle.
        RGB color = rainbow(place / 2 + 128 * (i - FIRST) + (bump > 256 ? 256 : bump) * 2);
        if (visible) {
            // One stripe every three pixels. With two, they would only seem to blink in place.
            unsigned wave = (place + 256 * i) % 768;
            wave = wave < 384 ? wave : 767 - wave;
            color = mix_colors(color, mix_colors(black, layer_color[shown], 32 + wave * 224 / 384), visible);
        }
        for (unsigned d = 0; d < DROPS; ++d)
            color = mix_colors(color, drops[d].color, layer ? rings[d] * 3 / 4 : rings[d] / 2);
        pixels[i] = mix_colors(black, color, awake);
    }
}
