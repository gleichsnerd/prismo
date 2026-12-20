# Prismo (DAW) -- cargo underneath, so the top-level make finds it.
#   make        build it (release)
#   make test   its tests (the UI ones draw with tiny-skia, no GPU needed)
#   make run    open the demo set

.PHONY: all test run clean

all:
	cargo build --release

test:
	ICED_TEST_BACKEND=tiny-skia cargo test

run:
	cargo run --release

clean:
	cargo clean
