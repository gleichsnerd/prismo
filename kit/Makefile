# Prismo Kit -- build the library, the example and the tests. It is built on Prismo
# Sampler: the sampler's sources are compiled into the kit's library, so linking
# libprismo_kit is all a host needs.
#
#   make            libprismo_kit.a and libprismo_kit.so (or .dylib) in build/
#   make test       build and run the tests
#   make examples   build/render_beat, which writes beat.wav
#   make bench      time a busy pattern (tools/bench.c)
#   make docs       regenerate docs/parameters.md
#   make install    PREFIX=/usr/local by default

CC      ?= cc
PREFIX  ?= /usr/local
BUILD   := build
SAMPLER := ../sampler
UNAME   := $(shell uname -s)
SOEXT   := $(if $(filter Darwin,$(UNAME)),dylib,so)

CFLAGS  ?= -O2
CFLAGS  += -std=c11 -fPIC -fvisibility=hidden -fno-math-errno -fno-trapping-math \
           -Wall -Wextra -Wno-unused-parameter -Iinclude -Isrc -I$(SAMPLER)/include -DPRISMO_KIT_SHARED -DPRISMO_SAMPLER_SHARED
LDLIBS  := -lm

SRCS  := $(wildcard src/*.c)
SSRCS := $(wildcard $(SAMPLER)/src/*.c)
OBJS  := $(patsubst src/%.c,$(BUILD)/obj/%.o,$(SRCS)) $(patsubst $(SAMPLER)/src/%.c,$(BUILD)/obj/sampler/%.o,$(SSRCS))
HDRS  := include/prismo_kit.h $(wildcard src/*.h) $(SAMPLER)/include/prismo_sampler.h $(wildcard $(SAMPLER)/src/*.h)
LIB   := $(BUILD)/libprismo_kit.a
TOOL  = $(CC) -O2 -std=c11 -Wall -Iinclude -I$(SAMPLER)/include $< $(LIB) -o $@ $(LDLIBS)

.PHONY: all lib test examples bench docs install clean

all: lib

lib: $(LIB) $(BUILD)/libprismo_kit.$(SOEXT)

$(BUILD)/obj/%.o: src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) -c $< -o $@

$(BUILD)/obj/sampler/%.o: $(SAMPLER)/src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) -I$(SAMPLER)/src -c $< -o $@

$(LIB): $(OBJS)
	rm -f $@
	$(AR) rcs $@ $^

$(BUILD)/libprismo_kit.$(SOEXT): $(OBJS)
	$(CC) -shared $^ -o $@ $(LDLIBS)

$(BUILD)/test_prismo_kit: tests/test_prismo_kit.c $(LIB)
	$(TOOL)
$(BUILD)/render_beat: examples/render_beat.c $(LIB)
	$(TOOL)
$(BUILD)/bench: tools/bench.c $(LIB)
	$(TOOL)
$(BUILD)/gen_param_docs: tools/gen_param_docs.c $(LIB)
	$(TOOL)

test: $(BUILD)/test_prismo_kit
	$(BUILD)/test_prismo_kit

examples: $(BUILD)/render_beat

bench: $(BUILD)/bench
	$(BUILD)/bench

docs: $(BUILD)/gen_param_docs
	$(BUILD)/gen_param_docs > docs/parameters.md

install: lib
	install -d $(PREFIX)/include $(PREFIX)/lib
	install -m 644 include/prismo_kit.h $(SAMPLER)/include/prismo_sampler.h $(PREFIX)/include/
	install -m 644 $(LIB) $(BUILD)/libprismo_kit.$(SOEXT) $(PREFIX)/lib/

clean:
	rm -rf $(BUILD)
