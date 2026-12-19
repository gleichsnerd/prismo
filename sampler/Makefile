# Prismo Sampler -- build the library, the example and the tests.
#
#   make            libprismo_sampler.a and libprismo_sampler.so (or .dylib) in build/
#   make test       build and run the tests
#   make examples   build/render_keys, which writes keys.wav
#   make bench      time 64 voices of a stereo sample (tools/bench.c)
#   make docs       regenerate docs/parameters.md from the sampler
#   make install    PREFIX=/usr/local by default

CC      ?= cc
PREFIX  ?= /usr/local
BUILD   := build
UNAME   := $(shell uname -s)
SOEXT   := $(if $(filter Darwin,$(UNAME)),dylib,so)

CFLAGS  ?= -O2
CFLAGS  += -std=c11 -fPIC -fvisibility=hidden -fno-math-errno -fno-trapping-math \
           -Wall -Wextra -Wno-unused-parameter -Iinclude -Isrc -DPRISMO_SAMPLER_SHARED
LDLIBS  := -lm

SRCS := $(wildcard src/*.c)
OBJS := $(patsubst src/%.c,$(BUILD)/obj/%.o,$(SRCS))
HDRS := include/prismo_sampler.h $(wildcard src/*.h)
LIB  := $(BUILD)/libprismo_sampler.a

.PHONY: all lib test examples bench docs install clean

all: lib

lib: $(LIB) $(BUILD)/libprismo_sampler.$(SOEXT)

$(BUILD)/obj/%.o: src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) -c $< -o $@

$(LIB): $(OBJS)
	rm -f $@
	$(AR) rcs $@ $^

$(BUILD)/libprismo_sampler.$(SOEXT): $(OBJS)
	$(CC) -shared $^ -o $@ $(LDLIBS)

$(BUILD)/%: tests/%.c $(LIB)
	$(CC) -O2 -std=c11 -Wall -Iinclude $< $(LIB) -o $@ $(LDLIBS)

$(BUILD)/render_keys: examples/render_keys.c $(LIB)
	$(CC) -O2 -std=c11 -Wall -Iinclude $< $(LIB) -o $@ $(LDLIBS)

$(BUILD)/bench: tools/bench.c $(LIB)
	$(CC) -O2 -std=c11 -Wall -Iinclude $< $(LIB) -o $@ $(LDLIBS)

$(BUILD)/gen_param_docs: tools/gen_param_docs.c $(LIB)
	$(CC) -O2 -std=c11 -Wall -Iinclude $< $(LIB) -o $@ $(LDLIBS)

test: $(BUILD)/test_prismo_sampler
	$(BUILD)/test_prismo_sampler

examples: $(BUILD)/render_keys

bench: $(BUILD)/bench
	$(BUILD)/bench

docs: $(BUILD)/gen_param_docs
	$(BUILD)/gen_param_docs > docs/parameters.md

install: lib
	install -d $(PREFIX)/include $(PREFIX)/lib
	install -m 644 include/prismo_sampler.h $(PREFIX)/include/
	install -m 644 $(LIB) $(BUILD)/libprismo_sampler.$(SOEXT) $(PREFIX)/lib/

clean:
	rm -rf $(BUILD)
