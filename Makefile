# Prismo -- build and test every part from the top.
#
#   make           build every part that exists
#   make test      run every part's tests
#   make clean
#   make <part>    engine, sampler, kit (plugin, daw and wish once they exist)

PARTS := $(patsubst %/Makefile,%,$(wildcard */Makefile))

.PHONY: all test clean $(PARTS)

all: $(PARTS)

$(PARTS):
	$(MAKE) -C $@

test:
	@for p in $(PARTS); do echo "== $$p"; $(MAKE) -C $$p test || exit 1; done

clean:
	@for p in $(PARTS); do $(MAKE) -C $$p clean; done
