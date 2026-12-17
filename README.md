# optozorax's A970 layout and OptoMouse

My layout for the [open firmware of the wired DAREU A970](https://github.com/optozorax/dareu-a970), and the Windows program that goes with it.

## Layers

Holding a side button gives every other button and the wheel another meaning, and the lights show which one is on. [All of it](layout/README.md) works without any program on the PC; [OptoMouse](app/README.md) makes the red layer smarter.

<img src="images/optomouse-layers.jpg" alt="The four layers as OptoMouse shows them: tabs, windows, volume and precision, games" width="720">

## What the mouse sees

An optical mouse is a small camera. A program of our own in its sensor sends the pictures to the PC, 36 × 36 pixels, up to 30 times a second.

<img src="images/surfaces.png" alt="Moving pictures from the sensor on different surfaces" width="816">

## Statistics

Where the pointer has been and where buttons were pressed, since the first day. OptoMouse keeps them on the PC, nowhere else.

<img src="images/optomouse-paths.jpg" alt="OptoMouse's Statistics page: a map of every path of the pointer over the screen, with distance, clicks, notches and use of each layer" width="720">

## Build

The firmware core, its test tools and the flasher `a970` come from the firmware repository, which the Makefile expects next to this one as `DAREU`:

```sh
git clone https://github.com/optozorax/dareu-a970 DAREU
git clone https://github.com/optozorax/mouse_layout
```

`make DAREU=/path/to/it` takes it from another place.

| Folder | What |
| --- | --- |
| [layout/](layout/README.md) | Layers on the side buttons, a game layer, reactive lights, CPI per layer, and the sensor program for pictures |
| [app/](app/README.md) | OptoMouse: statistics, live sensor view, scroll settings, the window layer |
| `tools/camera.c` | The 8051 assembler that builds the sensor program |
| `tests/` | Every cell of the layer table, the lights, the counters and the pictures, offline |
| `verified/` | The last build that I have checked on my mouse; an upgrade installs it if a check fails |

```sh
make            # build/play-dev.bin and its 25-second check build build/play.bin
make test       # the layout on the core, compiled for the PC
make upgrade    # on the mouse: the check build, then play-dev.bin, with a970
```

OptoMouse builds with `cargo build --release` in `app/`, on Windows or with `cargo.exe` from WSL.

## On the mouse

**The first time,** with the original firmware still on the mouse, install the `default` layout as the [firmware's README](https://github.com/optozorax/dareu-a970#install) says: that saves the original's settings. `make upgrade` here would write over them, because the check build is padded, and `a970` refuses that.

**After that,** `make upgrade` is enough. `a970` runs the check build first: it must answer, its sensor must work, and it must be silent at rest. If it fails, the build in `verified/` goes on instead. Layers, scrolling and pictures are not part of that check, so try them afterwards. OptoMouse has two tests for the connected mouse; exit the running one first:

```sh
cd app && cargo test -- --ignored --test-threads=1
```

**If the cable came out in between,** the mouse waits in its loader. `a970 info` shows the port, and the `a970 install` command that `make -n upgrade` prints finishes the job with `--port PORT --force` added. `--force` is needed because the padded check build reaches the place of the original's settings, which nothing can read then.

## License

MIT, see [LICENSE](LICENSE), with one exception. Every built firmware, the one in `verified/` too, contains the sensor's tracking program from DAREU's original firmware. It is not my work and not under this license; the firmware repository's [vendor/README.md](https://github.com/optozorax/dareu-a970/blob/master/vendor/README.md) says more. The sensor program for the pictures is mine.
