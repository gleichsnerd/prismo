# Prismo Instruments -- build the library, the example and the tests.
#
#   make            libprismo_instruments.a and libprismo_instruments.so (or .dylib) in build/
#   make test       build and run the tests
#   make examples   build/render_all, which writes a few bars of every instrument to a folder
#   make bench      what each instrument costs (tools/bench.c)
#   make docs       regenerate docs/parameters.md
#   make install    PREFIX=/usr/local by default

CC      ?= cc
PREFIX  ?= /usr/local
BUILD   := build
UNAME   := $(shell uname -s)
SOEXT   := $(if $(filter Darwin,$(UNAME)),dylib,so)

CFLAGS  ?= -O2
CFLAGS  += -std=c11 -fPIC -fvisibility=hidden -fno-math-errno -fno-trapping-math \
           -Wall -Wextra -Wno-unused-parameter -Iinclude -DPRISMO_INSTRUMENTS_SHARED
LDLIBS  := -lm

SRCS  := $(wildcard src/*.c)
OBJS  := $(patsubst src/%.c,$(BUILD)/obj/%.o,$(SRCS))
HDRS  := include/prismo_instruments.h $(wildcard src/*.h)
LIB   := $(BUILD)/libprismo_instruments.a
TOOL  = $(CC) -O2 -std=c11 -Wall -Iinclude $< $(LIB) -o $@ $(LDLIBS)

.PHONY: all lib test examples bench docs install clean

all: lib

lib: $(LIB) $(BUILD)/libprismo_instruments.$(SOEXT)

$(BUILD)/obj/%.o: src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) -c $< -o $@

$(LIB): $(OBJS)
	rm -f $@
	$(AR) rcs $@ $^

$(BUILD)/libprismo_instruments.$(SOEXT): $(OBJS)
	$(CC) -shared $^ -o $@ $(LDLIBS)

$(BUILD)/test_prismo_instruments: tests/test_prismo_instruments.c $(LIB)
	$(TOOL)
$(BUILD)/render_all: examples/render_all.c $(LIB)
	$(TOOL)
$(BUILD)/bench: tools/bench.c $(LIB)
	$(TOOL)
$(BUILD)/gen_param_docs: tools/gen_param_docs.c $(LIB)
	$(TOOL)

test: $(BUILD)/test_prismo_instruments
	$(BUILD)/test_prismo_instruments
	python3 tests/check_presets.py

examples: $(BUILD)/render_all

bench: $(BUILD)/bench
	$(BUILD)/bench

docs: $(BUILD)/gen_param_docs
	$(BUILD)/gen_param_docs > docs/parameters.md

install: lib
	install -d $(PREFIX)/include $(PREFIX)/lib
	install -m 644 include/prismo_instruments.h $(PREFIX)/include/
	install -m 644 $(LIB) $(BUILD)/libprismo_instruments.$(SOEXT) $(PREFIX)/lib/

clean:
	rm -rf $(BUILD)
