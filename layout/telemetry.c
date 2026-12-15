// Numbers for the PC: live sensor data on request, and counters that run since power-up.
#include "features.h"

// Presses and notches per mode, then how often each mode was switched on. 16-bit, they wrap. The
// virtual presses and notches of tests do not count.
enum { MODES = 5 };
static uint16_t used_count[MODES][USES], mode_count[MODES];
static uint8_t mode;

void count_use(unsigned use) {
    used_count[mode][use] += !wheel_testing();
}

void stats_mode(uint8_t now) {
    if (now >= MODES || now == mode)
        return;
    mode = now;
    mode_count[mode] += !wheel_testing();
}

// Live data: one record per main loop tick, sent as PLY 0x90 packets of up to six records.
enum { RECORDS = 6, QUEUE = 48 };
typedef struct {
    int16_t dx, dy;
    uint8_t squal, motion; // motion 0xff: polling paused, values unknown
    uint16_t shutter;
} Record;
static Record queue[QUEUE];
static uint16_t queue_ms[QUEUE];
static uint8_t queue_head, queue_count, dropped;
static int8_t wheel_sum;
static bool telemetry;
static uint32_t telemetry_until;

// Path length in micrometers, whatever the CPI is at the moment.
static uint32_t distance_um;

static uint32_t square_root(uint32_t v) {
    uint32_t root = 0;
    for (uint32_t bit = 1u << 30; bit; bit >>= 2) {
        if (v >= root + bit) {
            v -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
    }
    return root;
}

static int32_t limited(int32_t v) {
    return v > 2047 ? 2047 : v < -2047 ? -2047 : v;
}

static void measure(const Sample *s) {
    static uint32_t rest; // of the division, so that slow movement is not lost
    if (!s->x && !s->y)
        return;
    int32_t x = limited(s->x), y = limited(s->y);
    rest += square_root((uint32_t)(x * x + y * y) << 8) * 25400; // 1/16 count
    uint32_t counts = 16 * 50 * (cpi + 1u);                      // per inch, in the same unit
    distance_um += rest / counts;
    rest %= counts;
}

void telemetry_tick(const Sample *s) {
    measure(s);
    if (!telemetry)
        return;
    if ((int32_t)(ticks - telemetry_until) > 0) {
        telemetry = false;
        queue_count = 0;
        return;
    }
    if (queue_count == QUEUE) { // host too slow: drop the oldest
        queue_head = (queue_head + 1) % QUEUE;
        --queue_count;
        if (dropped < 255)
            ++dropped;
    }
    unsigned i = (queue_head + queue_count++) % QUEUE;
    bool live = (diag.flags & 3) == 1;
    queue[i] = (Record){s->x, s->y, sensor_report.squal, live ? sensor_report.motion : 0xff,
                        sensor_report.shutter};
    queue_ms[i] = ticks;
    int sum = wheel_sum + s->wheel;
    wheel_sum = sum > 127 ? 127 : sum < -127 ? -127 : sum;
}

bool telemetry_stream(uint8_t data[64]) {
    if (!queue_count || (queue_count < RECORDS && (uint16_t)(ticks - queue_ms[queue_head]) < 8))
        return false;
    unsigned n = queue_count < RECORDS ? queue_count : RECORDS;
    for (unsigned i = 0; i < 64; ++i)
        data[i] = 0;
    data[0] = 'P', data[1] = 'L', data[2] = 'Y', data[3] = 0x90;
    put16(data + 4, queue_ms[queue_head]);
    put16(data + 6, queue_ms[(queue_head + n - 1) % QUEUE]);
    data[8] = diag.switches;
    data[9] = wheel_sum;
    data[10] = sensor_report.sum, data[11] = sensor_report.max, data[12] = sensor_report.min;
    data[13] = sensor_report.observation;
    data[14] = n;
    data[15] = dropped;
    for (unsigned k = 0; k < n; ++k) {
        const Record *r = &queue[(queue_head + k) % QUEUE];
        uint8_t *o = data + 16 + 8 * k;
        put16(o, r->dx), put16(o + 2, r->dy);
        o[4] = r->squal, o[5] = r->motion, o[6] = r->shutter >> 8, o[7] = r->shutter;
    }
    queue_head = (queue_head + n) % QUEUE;
    queue_count -= n;
    wheel_sum = 0;
    dropped = 0;
    return true;
}

void telemetry_reset(void) {
    telemetry = false;
    queue_count = 0;
}

// Opcode 16: live data for byte 4 seconds, 0 stops.
// Opcode 22: presses and notches since power-up as 16-bit numbers that wrap, for each mode (the
// layout's layer, for example) left, right, wheel button, notches up, notches down and DPI button.
// Opcode 23: more counters from byte 8. A nonzero tag in bytes 4-7 is kept until the mouse loses
// power, so that a PC program knows whether the counters went on since it last looked.
// Byte 36 lists the optional parts: 1 video, 4 wheel log and self-tests.
void telemetry_packet(uint8_t r[64]) {
    static uint32_t tag;
    if (r[3] == 16) {
        telemetry = r[4];
        telemetry_until = ticks + r[4] * 1000u;
        queue_count = 0;
        wheel_sum = 0;
        dropped = 0;
    } else if (r[3] == 22) {
        for (unsigned i = 0; i < MODES * USES; ++i)
            put16(r + 4 + 2 * i, used_count[i / USES][i % USES]);
    } else {
        uint32_t wanted = r[4] | r[5] << 8 | r[6] << 16 | (uint32_t)r[7] << 24;
        put32(r + 4, tag); // the one from before
        if (wanted)
            tag = wanted;
        for (unsigned i = 0; i < MODES; ++i)
            put16(r + 8 + 2 * i, mode_count[i]);
        put32(r + 20, distance_um);
        put32(r + 24, wheel_flips);
        put32(r + 28, wheel_changes);
        put32(r + 32, ticks);
        r[36] = 1 // optional parts in this build: video
#ifdef WITH_WHEEL_LOG
                | 4
#endif
            ;
    }
}
