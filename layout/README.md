# Layers and lights

This is optozorax's layout for the DAREU A970 firmware: `layouts/README.md` in the firmware repository (`../DAREU`) explains layouts. [layers.c](layers.c) turns the side buttons into layers and holds the CPI values, [lights.c](lights.c) draws the lights. The layers are fixed in the firmware.

| | None | Tabs, green | Windows, red | Both, blue | Game, pink |
| --- | --- | --- | --- | --- | --- |
| How | | Hold back | Hold forward | Hold both | Underside button, on and off |
| Left | Click | New tab, Ctrl+T | Nothing · F13 | Click | Click |
| Right | Click | Close tab, Ctrl+W | Alt+F4 · F14 | Click | Click |
| Wheel button | Click | Reopen tab, Ctrl+Shift+T | Win+Down · F15 | Play/pause | Click |
| Wheel up | Scroll | Ctrl+PageUp | Alt+Shift+Esc · F16 | Volume up | One plain notch |
| Wheel down | Scroll | Ctrl+PageDown | Alt+Esc · F17 | Volume down | One plain notch |
| DPI button | Win+Shift+S | Win+Shift+S | Win+Shift+S | Win+Shift+S | Next CPI step |
| Side buttons | Nothing | | | | Mouse buttons 4 and 5 |
| CPI | Normal | Normal | Normal | Slow | Normal until changed, then its own |

The second entry in the red column applies while the PC program runs. [OptoMouse](../app/README.md) knows which windows are open, so the mouse only reports what happened: F13 to F17, and F18 when the left button goes up after F13.

## Rules

- A layer is on from the moment its button goes down. Nothing depends on timing.
- Blue stays until both side buttons are up.
- A button keeps the meaning it had when it was pressed. A layer does not interrupt a drag, and releasing the side button first leaks no click.
- Every shortcut is one tap. Holding a button never repeats it.
- Reports wait until the PC has taken the one before. Up to 16 taps queue up.
- Suspend and a bus reset release all keys. Switches that are down at that moment stay silent until they are released.
- Scrolling pauses while a shortcut is on its way, because Ctrl would turn it into zoom.
- The mouse reports only changes. Windows takes every report as somebody's input, even an empty one, and would never switch the screen off.

## Lights

Without a layer a slow rainbow runs along the rear strip. The wheel pushes it, a click sends a ring through it from the left end, the right end or the middle, and it dims after 20 seconds without use. A layer shows stripes in its color that travel along the strip.

The DPI light shows the CPI in use: 400 blue, 800 cyan, 1200 green, 1600 yellow, 2000 orange, 3000 red. Values in between get a color in between.

## USB access

| Opcode | Request | Effect |
| --- | --- | --- |
| 19 (`0x13`) | Byte 4 = 0 | Read |
| | Byte 4 = 1 | Save the scroll settings (`../DAREU/docs/wheel.md`, Scroll feel), the normal CPI and the slow CPI in flash |
| | Byte 4 = 2, normal CPI code, slow CPI code | Change both CPI values until a restart |
| 20 (`0x14`) | Byte 4 = seconds | The PC program runs for at least this long. 0 ends it. |

Both reply from byte 8: saved state (0 nothing saved, 1 saved, 2 changed since), normal CPI code, slow CPI code, layer, CPI code in use, PC program running. A CPI code is CPI / 50 − 1. Layers count in the order of the table, from 0.

[mouse.rs](../app/src/mouse.rs) in OptoMouse uses both, and `a970 ask 19 0` shows the answer by hand. [tests/layers.c](../tests/layers.c) covers every cell of the table offline.

## Pictures and counters

[features.c](features.c) wires [video.c](video.c) and [telemetry.c](telemetry.c) into the core's hooks. The pictures need a program of our own in the sensor, [camera.a51](camera.a51), which [tools/camera.c](../tools/camera.c) assembles into `camera.bin`. The numbers below are hexadecimal.

| Opcode | Request after `PLY` and the opcode | Reply |
| --- | --- | --- |
| `10` | Seconds, up to 255, or 0 to stop | Telemetry: `PLY 90` packets with one record per millisecond, read by [live.rs](../app/src/live.rs) |
| `15` | Seconds up to 5 at byte 4, 0 to stop. Byte 5 is 1 to start, 0 to renew a running video. | Byte 8 is 1 while video runs. Pictures follow as `PLY 95` packets: part 0–23 at byte 4, picture number u16 at byte 5, 54 pixels from byte 7, device ms u16 at byte 61. |

### Counters

The mouse counts since power-up, in every layer, the game layer too. `counters()` in [mouse.rs](../app/src/mouse.rs) reads all of it.

| Opcode | Reply |
| --- | --- |
| `16` | From byte 4, for each of five modes, which the layout sets with `stats_mode()` (its layers, for example), six u16: left, right, wheel button, notches away from the hand, notches toward it, DPI button. They wrap at 65,536. |
| `17` | A u32 tag at byte 4, from the request before. From byte 8 five u16: how often each layer was switched on. From byte 20 as u32: distance in µm, changes of the raw wheel contacts, changes that passed the filter, device ms. Byte 36: parts in this build, 1 video, 4 wheel log. |

Send a nonzero tag at byte 4 of `17` to mark the counters. If the mouse still returns it later, they went on without a restart. The distance uses the assumed CPI, so it is as exact as the CPI setting.
