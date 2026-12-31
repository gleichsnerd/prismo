# Prismo in your hands -- the app for handhelds. It's built on Pocketry, at the version in pocketry.ref,
# and always with the engine, the kit and the sampler beside this folder.
#
#   make            Pocketry and the engines, built for this computer
#   make run        open it in a window
#   make test       its tests
#   make package    build/dist/prismo-linux-aarch64.zip, for the TrimUI Brick and others like it
#   make brick      make package, then put it on the Brick over Wi-Fi; needs only uv. Close Prismo there first
#   make sounds     bring the DAW's synth sounds across again, after they've changed
#   make splash     draw the opening's logo again, after a change to brand/make_brand.py
#   make clean
#
# POCKETRY=/path/to/pocketry uses a checkout of yours, as it's committed. PYTHON is any with pygame in it;
# make package needs ziglang too, and make test numpy. BRICK=root@192.168.1.20 is a Brick that KNULLI.local
# doesn't find, and PORTS its ports folder.

PYTHON  ?= python3
BRICK   ?= root@KNULLI.local
PORTS   ?= /userdata/roms/ports
ZIP     := build/dist/prismo-linux-aarch64.zip
POCKET  := build/pocketry
SOURCES := $(wildcard ../engine/src/*.[ch] ../engine/src/*/*.[ch] ../engine/include/*.h ../kit/src/*.[ch] ../kit/include/*.h \
                      ../sampler/src/*.[ch] ../sampler/fonts/*.[ch] ../sampler/include/*.h \
                      ../instruments/src/*.[ch] ../instruments/include/*.h)
export PYTHONPATH := $(abspath $(POCKET))

.PHONY: all fetch run test package brick sounds splash clean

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

# One connection for the check, the copy and the unzip, so a password is asked for once. The [p] keeps pgrep
# from finding this command itself.
brick:
	uv run --no-project --with ziglang --with pygame-ce $(MAKE) package PYTHON=python
	@echo "Putting it on $(BRICK)"
	@ssh $(BRICK) 'if pgrep -f "[p]rismo/main.py" >/dev/null; then \
	    echo "Prismo is open on the Brick. Close it, then make brick again." >&2; exit 1; fi; \
	  cat > /tmp/prismo.zip && cd "$(PORTS)" && unzip -oq /tmp/prismo.zip && rm /tmp/prismo.zip' < $(ZIP)
	@echo "Prismo is on the Brick. If it's new there, Update Gamelists shows it in Ports."

sounds:
	$(PYTHON) tools/make_library.py

splash: fetch
	$(PYTHON) tools/make_splash.py

clean:
	rm -rf build
