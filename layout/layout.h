// Shared by the two files of this layout.
#pragma once
#include "mouse.h"

enum { LAYER_NONE, LAYER_TABS, LAYER_WINDOWS, LAYER_BOTH, LAYER_GAME };
enum { IN_LEFT, IN_RIGHT, IN_MIDDLE, IN_WHEEL_UP, IN_WHEEL_DOWN, INPUTS };

// layers.c
uint8_t layer_now(void);
RGB cpi_color(uint8_t code);

// lights.c
void glow_press(unsigned input);
void glow_turn(int8_t direction);
void glow_flash(RGB color);
void glow_touch(uint32_t ms); // somebody is using the mouse
RGB mix_colors(RGB a, RGB b, unsigned part);
