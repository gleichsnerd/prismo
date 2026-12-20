# Prismo as a plugin -- build the CLAP and run its tests.
#
#   make            build/prismo.clap (on a Mac, build/Prismo.clap, a bundle)
#   make test       load it in a small host of our own and play it
#   make install    into ~/.clap (Linux) or ~/Library/Audio/Plug-Ins/CLAP (Mac)
#   make clean
#
# The engine's sources are compiled straight into the plugin, so it needs nothing beside it.
# Only clap_entry is exported.

CC      ?= cc
BUILD   := build
ENGINE  := ../engine
UNAME   := $(shell uname -s)

CFLAGS  ?= -O2
FLAGS   := -std=c11 -fPIC -fvisibility=hidden -fno-math-errno -fno-trapping-math \
           -Wall -Wextra -Wno-unused-parameter -Ithird_party/clap/include -I$(ENGINE)/include -I$(ENGINE)/src
LDLIBS  := -lm -lpthread

SRCS  := $(wildcard src/*.c)
ESRCS := $(wildcard $(ENGINE)/src/*.c $(ENGINE)/src/*/*.c)
OBJS  := $(patsubst src/%.c,$(BUILD)/obj/%.o,$(SRCS)) $(patsubst $(ENGINE)/src/%.c,$(BUILD)/obj/engine/%.o,$(ESRCS))
HDRS  := $(wildcard src/*.h) $(ENGINE)/include/prismo_engine.h $(wildcard $(ENGINE)/src/*.h $(ENGINE)/src/*/*.h)

ifeq ($(UNAME),Darwin)
FLAGS   += -arch arm64 -arch x86_64 -mmacosx-version-min=10.13
PLUGIN  := $(BUILD)/Prismo.clap
BINARY  := $(PLUGIN)/Contents/MacOS/Prismo
LINK    := -bundle -Wl,-exported_symbols_list,exports.txt -arch arm64 -arch x86_64 -mmacosx-version-min=10.13
DEST    := $(HOME)/Library/Audio/Plug-Ins/CLAP
else
PLUGIN  := $(BUILD)/prismo.clap
BINARY  := $(PLUGIN)
LINK    := -shared -Wl,--version-script=exports.map -Wl,--no-undefined
DEST    := $(HOME)/.clap
endif

.PHONY: all test install clean

all: $(PLUGIN)

$(BUILD)/obj/%.o: src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) $(FLAGS) -c $< -o $@

$(BUILD)/obj/engine/%.o: $(ENGINE)/src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) $(FLAGS) -c $< -o $@

$(BINARY): $(OBJS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) $(LINK) $^ -o $@ $(LDLIBS)

ifeq ($(UNAME),Darwin)
$(PLUGIN): $(BINARY) Info.plist
	cp Info.plist $(PLUGIN)/Contents/Info.plist
	printf 'BNDL????' > $(PLUGIN)/Contents/PkgInfo
	codesign --force --sign - $(PLUGIN) 2>/dev/null || true
endif

$(BUILD)/test_host: tests/test_host.c $(PLUGIN)
	$(CC) $(CFLAGS) -g -std=c11 -Wall -Wextra -Wno-unused-parameter -Ithird_party/clap/include $< -o $@ -ldl -lm

test: $(BUILD)/test_host
	$(BUILD)/test_host $(BINARY)

install: $(PLUGIN)
	mkdir -p $(DEST)
	rm -rf $(DEST)/$(notdir $(PLUGIN))
	cp -R $(PLUGIN) $(DEST)/

clean:
	rm -rf $(BUILD)
