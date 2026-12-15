// Wires this layout's extras into the core: statistics and pictures. The core knows neither.
#include "features.h"

void on_sample(const Sample *raw, uint32_t ms) {
    (void)ms;
    telemetry_tick(raw);
    video_tick();
}

// Any button ends the pictures and does nothing else, here in the mouse: nobody is stuck without a
// pointer when the PC program hangs.
bool on_press(uint8_t switches) {
    (void)switches;
    if (!video_on())
        return false;
    video_stop();
    return true;
}

bool on_stream(uint8_t data[64]) {
    return video_stream(data) || telemetry_stream(data);
}

uint8_t layout_parts(void) {
    return 1 | 8; // video, counters
}

bool features_packet(uint8_t data[64]) {
    if (data[0] != 'P' || data[1] != 'L' || data[2] != 'Y')
        return false;
    switch (data[3]) {
    case 16:
    case 22:
    case 23:
        telemetry_packet(data);
        break;
    case 21:
        video_packet(data);
        break;
    default:
        return false;
    }
    send_packet(data);
    return true;
}

static const uint8_t use_of[8] = {[SW_LEFT] = USE_LEFT + 1, [SW_RIGHT] = USE_RIGHT + 1,
                                  [SW_MIDDLE] = USE_MIDDLE + 1, [SW_DPI] = USE_DPI + 1};

void count_press(uint8_t button) {
    if (button < 8 && use_of[button])
        count_use(use_of[button] - 1);
}

void count_notches(int8_t notches) {
    int8_t direction = notches > 0 ? 1 : -1;
    for (int8_t left = notches; left; left -= direction)
        count_use(direction > 0 ? USE_UP : USE_DOWN);
}

// From on_suspend(true): when the PC sleeps the pictures stop now, since the camera program would
// keep the sensor awake. A USB reset may not restart the sensor, so there they only expire.
void features_suspend(void) {
    if (usb_suspended()) {
        video_stop();
    } else {
        video_expire();
        telemetry_reset();
    }
}
