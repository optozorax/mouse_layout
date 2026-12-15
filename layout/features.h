// The extras of this layout on top of the core: live data and counters (telemetry.c) and pictures
// from the sensor (video.c), wired into the core's hooks by features.c.
#pragma once
#include "app.h"

// telemetry.c
enum { USE_LEFT, USE_RIGHT, USE_MIDDLE, USE_UP, USE_DOWN, USE_DPI, USES };
void telemetry_tick(const Sample *s); // once per main loop tick, with the raw motion
bool telemetry_stream(uint8_t data[64]);
void telemetry_packet(uint8_t report[64]); // opcodes 16, 22 and 23
void telemetry_reset(void);
void count_use(unsigned use);
// Presses and notches are counted per mode, a number from 0 to 4: here the layer. Changing it
// counts as switching that mode on.
void stats_mode(uint8_t mode);

// video.c
bool video_on(void);
void video_tick(void);
void video_stop(void);
void video_expire(void); // safe in the USB reset handler: the video ends at the next tick
bool video_stream(uint8_t data[64]);
void video_packet(uint8_t report[64]); // opcode 21

// features.c
bool features_packet(uint8_t data[64]); // the PC program's opcodes 16 and 21 to 23
void count_press(uint8_t button);
void count_notches(int8_t notches);
void features_suspend(void);
