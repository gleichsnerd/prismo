# Prismo Sampler -- build the library, the font reader, the example and the tests.
#
#   make            libprismo_sampler.a and libprismo_sampler.so (or .dylib) in build/, with the font reader in them
#   make test       build and run the tests
#   make sanitize   run them again under the address and undefined behaviour sanitizers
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
           -Wall -Wextra -Wno-unused-parameter -Iinclude -DPRISMO_SAMPLER_SHARED
LDLIBS  := -lm

SRCS := $(wildcard src/*.c fonts/*.c)
OBJS := $(patsubst %.c,$(BUILD)/obj/%.o,$(SRCS))
HDRS := $(wildcard include/*.h src/*.h fonts/*.h)
TESTS := $(patsubst tests/%.c,%,$(wildcard tests/*.c))
LIB  := $(BUILD)/libprismo_sampler.a

.PHONY: all lib test sanitize examples bench docs install clean

all: lib

lib: $(LIB) $(BUILD)/libprismo_sampler.$(SOEXT)

$(BUILD)/obj/%.o: %.c $(HDRS)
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

test: $(TESTS:%=$(BUILD)/%)
	@for t in $^; do $$t || exit 1; done

sanitize:
	@mkdir -p $(BUILD)
	@for t in $(TESTS); do \
	    $(CC) -g -O1 -std=c11 -fsanitize=address,undefined -fno-sanitize-recover=all -Iinclude \
	        tests/$$t.c $(SRCS) -o $(BUILD)/$$t-sanitize $(LDLIBS) && $(BUILD)/$$t-sanitize || exit 1; done

examples: $(BUILD)/render_keys

bench: $(BUILD)/bench
	$(BUILD)/bench

docs: $(BUILD)/gen_param_docs
	$(BUILD)/gen_param_docs > docs/parameters.md

install: lib
	install -d $(PREFIX)/include $(PREFIX)/lib
	install -m 644 include/*.h $(PREFIX)/include/
	install -m 644 $(LIB) $(BUILD)/libprismo_sampler.$(SOEXT) $(PREFIX)/lib/

clean:
	rm -rf $(BUILD)
