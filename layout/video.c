// Live pictures from the optical sensor. They need our own program in the sensor,
// camera.a51, so the pointer stands still meanwhile. Any button ends it, here in the
// mouse: nobody is stuck without a pointer when the PC program hangs. It also ends by itself when
// the program stops renewing it. Then the sensor gets its tracking program back.
#include "features.h"

extern const uint8_t camera_program[4094]; // embedded by camera.S
enum {
    PART = 54,
    PARTS = AIM_FRAME_BYTES / PART,
    READ_BYTES = 15,         // of register 0x50 at once
    READS_PER_TICK = 6,      // 16.7 ms per picture at 2 MHz
    VIDEO_SETTLE_MS = 250,   // before the first capture. Earlier ones leave the capture logic stuck.
    VIDEO_LANDING_US = 1000, // from the trigger until the picture is in the sensor's memory
};
enum { VIDEO_OFF, VIDEO_WAITING, VIDEO_LANDING, VIDEO_READING, VIDEO_READY };

// Two pictures: one fills while the other goes out.
static uint8_t pictures[2][AIM_FRAME_BYTES];
static uint8_t video_state, filling, part = PARTS;
static uint16_t video_number, filled, video_stamp;
static uint32_t video_since, video_until, video_from, pause_us;

bool video_on(void) {
    return video_state != VIDEO_OFF;
}

static bool video_start(void) {
    if ((diag.flags & 3) != 1)
        return false; // no sensor, or something else uses it
    // The time between two pictures sets the exposure. Dark surfaces need more.
    pause_us = sensor_report.shutter * 62u;
    pause_us = pause_us < 15000 ? 15000 : pause_us > 40000 ? 40000 : pause_us;
    if (!sensor_start(camera_program)) {
        controls_resume(sensor_init());
        return false;
    }
    sensor_spi_fast(true);
    diag.flags |= 2; // no motion polling
    video_state = VIDEO_WAITING;
    part = PARTS;
    video_number = 0;
    video_from = ticks + VIDEO_SETTLE_MS;
    video_since = micros() - pause_us;
    return true;
}

void video_stop(void) {
    if (video_state == VIDEO_OFF)
        return;
    video_state = VIDEO_OFF;
    part = PARTS;
    controls_resume(sensor_init()); // tracking program, CPI and 1 MHz SPI
}

// Called from the USB reset handler, where restarting the sensor would stall the enumeration.
void video_expire(void) {
    video_until = ticks;
}

void video_tick(void) {
    if (video_state == VIDEO_OFF)
        return;
    if ((int32_t)(ticks - video_until) >= 0) {
        video_stop();
        return;
    }
    if (video_state == VIDEO_WAITING) {
        if ((int32_t)(ticks - video_from) < 0 || micros() - video_since < pause_us)
            return;
        sensor_write(0x12, 0x83);
        sensor_write(0x12, 0xc5);
        video_since = micros();
        video_state = VIDEO_LANDING;
    } else if (video_state == VIDEO_LANDING) {
        if (micros() - video_since < VIDEO_LANDING_US)
            return;
        sensor_write(0x50, 0); // rewind and stage the first read
        filled = 0;
        video_state = VIDEO_READING;
    } else if (video_state == VIDEO_READING) {
        for (unsigned k = 0; k < READS_PER_TICK && filled < AIM_FRAME_BYTES; ++k) {
            uint8_t burst[READ_BYTES];
            sensor_burst(0x50, burst, READ_BYTES, 8, 0);
            for (unsigned i = 0; i < READ_BYTES && filled < AIM_FRAME_BYTES; ++i)
                pictures[filling][filled++] = burst[i];
        }
        if (filled == AIM_FRAME_BYTES) {
            video_since = micros();
            video_state = VIDEO_READY;
        }
    }
    if (video_state == VIDEO_READY && part == PARTS) { // the picture before has gone out
        filling ^= 1;
        part = 0;
        video_stamp = ticks;
        ++video_number;
        video_state = VIDEO_WAITING;
    }
}

// PLY 0x95: part 0-23, picture number, 54 pixels, device time in ms. Columns from the left, each
// from the bottom up.
bool video_stream(uint8_t data[64]) {
    if (part == PARTS)
        return false;
    data[0] = 'P', data[1] = 'L', data[2] = 'Y', data[3] = 0x95;
    data[4] = part;
    put16(data + 5, video_number);
    const uint8_t *pixels = pictures[filling ^ 1] + part * PART;
    for (unsigned i = 0; i < PART; ++i)
        data[7 + i] = pixels[i];
    put16(data + 61, video_stamp);
    data[63] = 0;
    ++part;
    return true;
}

// Opcode 21: byte 4 is how many seconds the video may go on, up to 5, and 0 ends it. Byte 5 must
// be 1 to start it: a renewal never brings back a video that a button has ended. Byte 8 replies
// whether it runs.
void video_packet(uint8_t r[64]) {
    unsigned seconds = r[4] > 5 ? 5 : r[4];
    if (!seconds)
        video_stop();
    else if (video_state != VIDEO_OFF || (r[5] == 1 && video_start()))
        video_until = ticks + seconds * 1000;
    r[8] = video_on();
}
