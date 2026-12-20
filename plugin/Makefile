# Prismo's plugins -- build them and run their tests.
#
#   make            build/prismo.clap (on a Mac, build/Prismo.clap, a bundle): Prismo, the synth,
#                   and Prismo Kit, the drum machine, in one binary
#   make test       load it in a small host of our own and play it
#   make install    into ~/.clap (Linux) or ~/Library/Audio/Plug-Ins/CLAP (Mac)
#   make wrapped    VST3 (and on a Mac, AU) through clap-wrapper: see wrap/README.md
#   make clean
#
# The engine, the sampler and the kit are compiled straight into the plugin, with the factory
# wavetables, patches and kits, so it needs nothing beside it. Only clap_entry is exported.

CC      ?= cc
BUILD   := build
ENGINE  := ../engine
SAMPLER := ../sampler
KIT     := ../kit
UNAME   := $(shell uname -s)

CFLAGS  ?= -O2
FLAGS   := -std=c11 -fPIC -fvisibility=hidden -fno-math-errno -fno-trapping-math \
           -Wall -Wextra -Wno-unused-parameter
PLUGIN_INC := -Ithird_party/clap/include -Isrc -I$(ENGINE)/include -I$(KIT)/include -I$(SAMPLER)/include
LDLIBS  := -lm -lpthread

SRCS  := $(wildcard src/*.c src/*/*.c)
ESRCS := $(wildcard $(ENGINE)/src/*.c $(ENGINE)/src/*/*.c)
SSRCS := $(wildcard $(SAMPLER)/src/*.c)
KSRCS := $(wildcard $(KIT)/src/*.c)
OBJS  := $(patsubst src/%.c,$(BUILD)/obj/%.o,$(SRCS)) $(BUILD)/obj/factory.o \
         $(patsubst $(ENGINE)/src/%.c,$(BUILD)/deps/engine/%.o,$(ESRCS)) \
         $(patsubst $(SAMPLER)/src/%.c,$(BUILD)/deps/sampler/%.o,$(SSRCS)) \
         $(patsubst $(KIT)/src/%.c,$(BUILD)/deps/kit/%.o,$(KSRCS))
HDRS  := $(wildcard src/*.h src/*/*.h) $(wildcard $(ENGINE)/include/*.h $(ENGINE)/src/*.h $(ENGINE)/src/*/*.h) \
         $(wildcard $(SAMPLER)/include/*.h $(SAMPLER)/src/*.h $(KIT)/include/*.h $(KIT)/src/*.h)

ifeq ($(UNAME),Darwin)
ARCH    := -arch arm64 -arch x86_64 -mmacosx-version-min=10.13
FLAGS   += $(ARCH)
PLUGIN  := $(BUILD)/Prismo.clap
BINARY  := $(PLUGIN)/Contents/MacOS/Prismo
LINK    := -bundle -Wl,-exported_symbols_list,exports.txt $(ARCH)
DEST    := $(HOME)/Library/Audio/Plug-Ins/CLAP
else
PLUGIN  := $(BUILD)/prismo.clap
BINARY  := $(PLUGIN)
LINK    := -shared -Wl,--version-script=exports.map -Wl,--no-undefined
DEST    := $(HOME)/.clap
endif

.PHONY: all test install wrapped clean FORCE

all: $(PLUGIN)

$(BUILD)/obj/%.o: src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) $(FLAGS) $(PLUGIN_INC) -c $< -o $@

$(BUILD)/deps/engine/%.o: $(ENGINE)/src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) $(FLAGS) -I$(ENGINE)/include -I$(ENGINE)/src -c $< -o $@

$(BUILD)/deps/sampler/%.o: $(SAMPLER)/src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) $(FLAGS) -I$(SAMPLER)/include -I$(SAMPLER)/src -c $< -o $@

$(BUILD)/deps/kit/%.o: $(KIT)/src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) $(FLAGS) -I$(KIT)/include -I$(KIT)/src -I$(SAMPLER)/include -c $< -o $@

# the factory content, carried inside the plugin (embed runs here, so it's built for here)
$(BUILD)/embed: tools/embed.c
	@mkdir -p $(BUILD)
	cc -O1 -o $@ $<

# (made every time, but only replaced when something changed: the names have spaces in them,
# which make can't depend on)
$(BUILD)/factory.c: $(BUILD)/embed FORCE
	@$(BUILD)/embed $(BUILD)/tables.c pu_factory_tables $(ENGINE)/wavetables/*.wav
	@$(BUILD)/embed $(BUILD)/patches.c pu_factory_patches $(ENGINE)/presets/*.json
	@$(BUILD)/embed $(BUILD)/kits.c pu_factory_kits kits/*.json
	@(echo '#include "util/blob.h"'; cat $(BUILD)/tables.c $(BUILD)/patches.c $(BUILD)/kits.c | grep -v '^#include') > $@.new
	@cmp -s $@.new $@ && rm $@.new || mv $@.new $@

FORCE:

$(BUILD)/obj/factory.o: $(BUILD)/factory.c src/util/blob.h
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) $(FLAGS) -Isrc -w -c $< -o $@

$(BINARY): $(OBJS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) $(LINK) $^ -o $@ $(LDLIBS)

ifeq ($(UNAME),Darwin)
$(PLUGIN): $(BINARY) Info.plist
	cp Info.plist $(PLUGIN)/Contents/Info.plist
	printf 'BNDL????' > $(PLUGIN)/Contents/PkgInfo
	codesign --force --sign - $(PLUGIN) 2>/dev/null || true
endif

$(BUILD)/test_host: tests/test_host.c tests/more_tests.inc $(PLUGIN)
	$(CC) $(CFLAGS) -g -std=c11 -Wall -Wextra -Wno-unused-parameter -Ithird_party/clap/include $< -o $@ -ldl -lm -lpthread

test: $(BUILD)/test_host
	$(BUILD)/test_host $(BINARY)

install: $(PLUGIN)
	mkdir -p $(DEST)
	rm -rf $(DEST)/$(notdir $(PLUGIN))
	cp -R $(PLUGIN) $(DEST)/

wrapped:
	cmake -S wrap -B $(BUILD)/wrap -DCMAKE_BUILD_TYPE=Release
	cmake --build $(BUILD)/wrap --config Release -j

clean:
	rm -rf $(BUILD)
