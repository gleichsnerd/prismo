# Prismo -- build and test every part from the top.
#
#   make           build every part that exists
#   make test      run every part's tests
#   make clean
#   make <part>    engine, sampler, kit, instruments, plugin, daw, wish
#   make pocket    the handheld app, which fetches Pocketry from GitHub: see pocket/README.md
#   make brick     build the handheld app and put it on your Brick

PARTS := $(filter-out pocket,$(patsubst %/Makefile,%,$(wildcard */Makefile)))

.PHONY: all test clean skills pocket brick $(PARTS)

all: $(PARTS)

$(PARTS) pocket:
	$(MAKE) -C $@

brick:
	$(MAKE) -C pocket brick

test:
	@for p in $(PARTS); do echo "== $$p"; $(MAKE) -C $$p test || exit 1; done

clean:
	@for p in $(PARTS) pocket; do $(MAKE) -C $$p clean; done

# What the skills for Claude have in them of Wish, the sounds and the controls (see claude/README.md).
skills:
	$(MAKE) -C wish docs
	cd daw && PRISMO_WRITE_SKILLS=1 cargo test --test skills the_lists
