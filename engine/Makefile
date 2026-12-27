# Prismo Engine -- build the library, the examples and the tests.
#
#   make            libprismo_engine.a and libprismo_engine.so (or .dylib) in build/
#   make test       build and run the C tests, then the Python ones
#   make examples   build/render_chord, which writes chord.wav
#   make bench      time a heavy patch on one thread (tools/bench.c)
#   make race       play under ThreadSanitizer (tools/race.c)
#   make golden     GOLDEN=file: hash renders of many scenarios (save once, then check)
#   make docs       regenerate docs/parameters.md from the engine
#   make python     copy the library and factory content into python/prismo_engine
#                   (then: pip install ./python)
#   make install    PREFIX=/usr/local by default

CC      ?= cc
PREFIX  ?= /usr/local
BUILD   := build
UNAME   := $(shell uname -s)
SOEXT   := $(if $(filter Darwin,$(UNAME)),dylib,so)

CFLAGS  ?= -O2
CFLAGS  += -std=c11 -fPIC -fvisibility=hidden -fno-math-errno -fno-trapping-math \
           -Wall -Wextra -Wno-unused-parameter -Iinclude -Isrc -DPRISMO_SHARED
LDLIBS  := -lm -lpthread

SRCS := $(wildcard src/*.c src/*/*.c)
OBJS := $(patsubst src/%.c,$(BUILD)/obj/%.o,$(SRCS))
HDRS := include/prismo_engine.h $(wildcard src/*.h src/*/*.h)

.PHONY: all lib test examples bench race golden docs python install clean

all: lib

lib: $(BUILD)/libprismo_engine.a $(BUILD)/libprismo_engine.$(SOEXT)

$(BUILD):
	mkdir -p $@

$(BUILD)/obj/%.o: src/%.c $(HDRS)
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) -c $< -o $@

$(BUILD)/libprismo_engine.a: $(OBJS)
	rm -f $@
	$(AR) rcs $@ $^

$(BUILD)/libprismo_engine.$(SOEXT): $(OBJS)
	$(CC) -shared $^ -o $@ $(LDLIBS)

$(BUILD)/render_chord: examples/render_chord.c $(BUILD)/libprismo_engine.a
	$(CC) -O2 -std=c11 -Wall -Iinclude $< $(BUILD)/libprismo_engine.a -o $@ $(LDLIBS)

$(BUILD)/test_prismo_engine: tests/test_prismo_engine.c $(BUILD)/libprismo_engine.a
	$(CC) -O2 -std=c11 -Wall -Iinclude $< $(BUILD)/libprismo_engine.a -o $@ $(LDLIBS)

examples: $(BUILD)/render_chord

$(BUILD)/bench: tools/bench.c $(BUILD)/libprismo_engine.a
	$(CC) -O2 -std=c11 -Wall -Iinclude $< $(BUILD)/libprismo_engine.a -o $@ $(LDLIBS)

bench: $(BUILD)/bench
	$(BUILD)/bench

# the engine built again from its sources, with the sanitizer in it
$(BUILD)/race: tools/race.c $(SRCS) $(HDRS) | $(BUILD)
	$(CC) -std=c11 -O1 -g -fsanitize=thread -Wall -Iinclude -Isrc $< $(SRCS) -o $@ $(LDLIBS)

race: $(BUILD)/race
	$(BUILD)/race

GOLDEN ?= $(BUILD)/golden.txt
golden: lib
	PRISMO_LIB=$(abspath $(BUILD)/libprismo_engine.$(SOEXT)) PYTHONPATH=python python3 tools/golden.py \
	    $(if $(wildcard $(GOLDEN)),check,save) $(GOLDEN)

test: $(BUILD)/test_prismo_engine lib
	$(BUILD)/test_prismo_engine
	PRISMO_LIB=$(abspath $(BUILD)/libprismo_engine.$(SOEXT)) PYTHONPATH=python python3 -m unittest discover -s tests -p 'test_*.py'

docs: lib
	PRISMO_LIB=$(abspath $(BUILD)/libprismo_engine.$(SOEXT)) PYTHONPATH=python python3 tools/gen_param_docs.py > docs/parameters.md

python: lib
	cp $(BUILD)/libprismo_engine.$(SOEXT) python/prismo_engine/
	mkdir -p python/prismo_engine/factory
	rm -rf python/prismo_engine/factory/presets python/prismo_engine/factory/wavetables
	cp -r presets wavetables python/prismo_engine/factory/

install: lib
	install -d $(PREFIX)/include $(PREFIX)/lib
	install -m 644 include/prismo_engine.h $(PREFIX)/include/
	install -m 644 $(BUILD)/libprismo_engine.a $(BUILD)/libprismo_engine.$(SOEXT) $(PREFIX)/lib/

clean:
	rm -rf $(BUILD) python/prismo_engine/factory python/prismo_engine/libprismo_engine.*
