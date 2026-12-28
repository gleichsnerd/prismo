# Wish -- cargo underneath, so the top-level make finds it.
#   make        build it (release)
#   make test   its tests
#   make docs   write docs/reference.md again, from src/reference.rs

.PHONY: all test docs clean

all:
	cargo build --release

test:
	cargo test

docs:
	WISH_WRITE_DOCS=1 cargo test the_page_is_up_to_date

clean:
	cargo clean
