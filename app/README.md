# OptoMouse

A small Windows program for the A970 with [this repository's layout](../README.md). It sits in the tray, changes the mouse's settings, shows what the mouse sees, keeps statistics and does the window switching of the red layer.

```sh
cd app
cargo build --release      # target/release/optomouse.exe
```

**Start with Windows** copies the program to `%APPDATA%\OptoMouse` and starts that copy in the tray. A newer release build replaces the copy when you start it once. Closing the window leaves the program in the tray; its menu there ends it.

| Page | What it does |
| --- | --- |
| Pointer | The normal DPI, and the slow one while both side buttons are held |
| Scrolling | The boost curve with the latest rolls on it, inertia and smoothness. How it works: `../DAREU/docs/wheel.md`, section Scroll feel |
| Layers | A picture of each layer. They are [fixed in the firmware](../layout/README.md) |
| Live | Movement, surface quality, exposure, the wheel's contacts before and after the filter, and the sensor's camera |
| Statistics | The screen map, distance, clicks, notches, use of each layer and wear of the wheel, for all time |

Changes work at once and last until the mouse loses power. **Save in the mouse** keeps them there, for any computer, with or without this program.

<img src="../images/optomouse-scrolling.jpg" alt="The Scrolling page: the boost curve and its settings" width="600">

## Live and video

<img src="../images/optomouse-live.jpg" alt="The Live page: movement, the camera's picture, surface quality, exposure and the wheel's contacts" width="600">

The sensor either tracks or makes pictures, so the pointer stands still during video. Any mouse button ends it, and that press does nothing else. The mouse takes care of this by itself: if this program hangs or ends, the pointer is back within two seconds.

## Statistics

<img src="../images/optomouse-clicks.jpg" alt="The Statistics page with the map of clicks" width="600">

- **Paths.** Every pixel that the pointer crosses counts once per crossing, however fast it moves. Resting on a pixel adds nothing. Leaps that a program makes with the pointer are left out.
- **Clicks.** Where buttons were pressed.
- **Save as picture** writes the map in full resolution into your Pictures folder.
- **Numbers.** The mouse counts distance, clicks, notches and layers by itself, also while this program is closed. What happens on another computer counts too, unless the mouse loses power before it is back.
- **Wheel wear** is the number of false contact changes per notch that the filter had to remove.

Only positions and counts are kept, never what was under the pointer, and only in `%LOCALAPPDATA%\OptoMouse`. The map is saved every hour, when the program ends and when Windows shuts down. In the Games layer the map records nothing; this program looks which layer is on once a second, so up to a second after the switch can still be on it. The numbers below the map are the mouse's own counts and go on in every layer, the Games layer too. Other mice are never recorded. Each screen resolution has a map of its own. To start from zero, exit the program and delete the folder.

## The red layer

Once a second the program tells the mouse that it is running. The mouse then sends F13 to F18 from the red layer instead of Windows' own shortcuts, and the program receives them as hotkeys. If it ends, the mouse notices within three seconds.

**F13 to F18 belong to this program while it runs,** from any keyboard and without the mouse too: Windows cannot tell who pressed a hotkey. Few keyboards have these keys, but macro pads and remapped keys often use them. F13 drags the window under the pointer, **F14 closes it**, F15 minimizes it, F16 and F17 switch windows, and F18 ends a drag. Other programs do not see the keys meanwhile. If another program has taken one of them first, this one says so and leaves the red layer to Windows' own shortcuts.

- **Wheel.** Goes through the open windows in taskbar order. Pinned programs that are not running are skipped. A minimized window opens when you reach it and is minimized again when you roll past it.
- **Left.** Drags the window under the pointer from anywhere inside it. A maximized window is restored first. Fullscreen windows stay where they are.
- **Right, wheel button.** Close and minimize the window under the pointer, as its own title bar buttons would.

Windows running as administrator can only be controlled if this program runs as administrator too.

Windows has no interface for the order of the taskbar. What the taskbar tells screen readers contains the programs with open windows from left to right, but not which window is whose. The program matches them by name and corrects itself: when a window is in front, its button is the active one. Windows of one program follow in the order in which they appeared. This was checked on Windows 10 22H2. Where the taskbar cannot be read, as may be the case on Windows 11, the order of appearance is all there is.

## Source

| File | Contents |
| --- | --- |
| [mouse.rs](src/mouse.rs) | The USB thread: presence, settings, layer, counters, live data |
| [window_layer.rs](src/window_layer.rs) | Hotkeys and everything done to windows |
| [taskbar.rs](src/taskbar.rs), [programs.rs](src/programs.rs) | The order of the taskbar, and which window belongs where |
| [live.rs](src/live.rs), [live_view.rs](src/live_view.rs) | Packets of the Live page, and the page |
| [recorder.rs](src/recorder.rs), [screen_map.rs](src/screen_map.rs) | Following the pointer, and the map with its file |
| [numbers.rs](src/numbers.rs), [statistics_view.rs](src/statistics_view.rs) | Sums for all time, and the Statistics page |
| [curve.rs](src/curve.rs), [layers_view.rs](src/layers_view.rs) | The boost curve and the layer pictures |
| [tray.rs](src/tray.rs), [startup.rs](src/startup.rs) | Tray icon, startup entry, single copy |

`cargo test` checks the parts without hardware. `cargo test -- --ignored` changes and restores the settings of the connected mouse and plays a second of video. `optomouse --windows` in a debug build lists the open windows in order. `OPTOMOUSE_TEST=1` limits a debug build to windows whose title starts with `OptoMouse test`, so that a test can press the mouse's virtual buttons. `OPTOMOUSE_SHOTS=folder` makes a debug build write a picture of every page. Set `OPTOMOUSE_DATA` to another folder with it: the copy then leaves a running OptoMouse, its statistics and the mouse's counters alone.
