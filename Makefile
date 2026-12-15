# The optozorax layout and OptoMouse. The firmware core, its tests and the flasher come from the
# firmware repository, next to this one unless DAREU names another folder.
DAREU ?= ../DAREU
HOSTCC ?= cc
export DAREU := $(abspath $(DAREU))
HOST = $(HOSTCC) -std=gnu11 -O2 -Wall -Wextra -Werror -Wredundant-decls -fsanitize=undefined -fno-sanitize-recover

.PHONY: all test upgrade clean FORCE
# The firmware repository's Makefile builds the layout from this folder; the images are copied here. The check build is
# padded to 0xe800 to prove that the loader writes the highest pages (V108's settings are long gone here).
all: layout/camera.bin FORCE
	$(MAKE) -C $(DAREU) --no-print-directory LAYOUT=optozorax LAYOUT_DIR=$(CURDIR)/layout FILL=0xe800 build/play.bin build/play-dev.bin
	cp $(DAREU)/build/play.bin $(DAREU)/build/play-dev.bin build/

# The sensor program for the pictures, our own.
build/camera: tools/camera.c Makefile
	mkdir -p build
	$(HOST) $< -o $@

layout/camera.bin: layout/camera.a51 build/camera
	build/camera $< $@

# The layout on the core, compiled for the PC and driven by the firmware repository's tests/play.h.
build/test-layers: tests/layers.c $(wildcard layout/*.c layout/*.h) FORCE
	mkdir -p build
	$(HOST) -I$(DAREU)/firmware -I$(DAREU)/tests $< $(DAREU)/tests/play.c $(DAREU)/firmware/defaults.c \
	    $(wildcard layout/*.c) -lm -o $@

build/test-camera: tests/camera.c tools/camera.c Makefile
	mkdir -p build
	$(HOST) $< -o $@

test: all build/test-layers build/test-camera
	./build/test-camera
	./build/test-layers

# On the mouse: the check build for 25 seconds, then the new firmware, or the last verified one if the
# check fails. What a970 cannot check, OptoMouse's own tests do afterwards, see README.md.
FALLBACK = verified/playdev-ownpage-a4b8.bin
# As the firmware repository's `make a970` names it: the Windows program from WSL.
A970 = $(DAREU)/build/a970$(if $(shell command -v cargo.exe),.exe)
upgrade: all
	$(MAKE) -C $(DAREU) --no-print-directory a970
	$(A970) install build/play-dev.bin \
	    --check build/play.bin --fallback $(FALLBACK) --write

clean:
	$(RM) build/play.bin build/play-dev.bin build/camera build/test-layers build/test-camera layout/camera.bin
