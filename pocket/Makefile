# Prismo in your hands -- the app for handhelds. It's built on Pocketry, at the version in pocketry.ref,
# and always with the engine, the kit and the sampler beside this folder.
#
#   make            Pocketry and the engines, built for this computer
#   make run        open it in a window
#   make test       its tests
#   make package    build/dist/prismo-linux-aarch64.zip, for the TrimUI Brick and others like it
#   make sounds     bring the DAW's synth sounds across again, after they've changed
#   make clean
#
# POCKETRY=/path/to/pocketry uses a checkout of yours, as it's committed. PYTHON is any with pygame in it;
# make package needs ziglang too, and make test numpy.

PYTHON  ?= python3
POCKET  := build/pocketry
SOURCES := $(wildcard ../engine/src/*.[ch] ../engine/src/*/*.[ch] ../engine/include/*.h ../kit/src/*.[ch] ../kit/include/*.h \
                      ../sampler/src/*.[ch] ../sampler/include/*.h \
                      ../instruments/src/*.[ch] ../instruments/include/*.h)
export PYTHONPATH := $(abspath $(POCKET))

.PHONY: all fetch run test package sounds clean

all: build/here.stamp

fetch:
	@POCKETRY="$(POCKETRY)" tools/fetch_pocketry.sh

build/pocketry.stamp: fetch ;

build/here.stamp: build/pocketry.stamp $(SOURCES)
	$(PYTHON) $(POCKET)/tools/build_native.py
	@touch $@

run: all
	$(PYTHON) app/main.py

test: all
	SDL_VIDEODRIVER=dummy SDL_AUDIODRIVER=dummy PK_AUDIO=null $(PYTHON) -m unittest discover -s tests -v

package: fetch
	$(PYTHON) $(POCKET)/tools/package_port.py app --name Prismo --out build/dist

sounds:
	$(PYTHON) tools/make_library.py

clean:
	rm -rf build
