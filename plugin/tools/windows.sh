#!/bin/sh
# Build Prismo.clap for Windows with MinGW from Linux (or a Mac with mingw-w64), and the
# Windows tests: build/win/Prismo.clap, build/win/test_host.exe, build/win/gui_test_win.exe.
# Run the tests on Windows, or under Wine:
#     cd plugin && wine build/win/test_host.exe build/win/Prismo.clap
#     cd plugin && wine build/win/gui_test_win.exe build/win/Prismo.clap build/win
set -e
cd "$(dirname "$0")/.."
CC=${CC:-x86_64-w64-mingw32-gcc}
OUT=build/win
mkdir -p $OUT/obj
make -s build/factory.c   # the factory content, made by the host's compiler
FLAGS="-O2 -std=c11 -fno-math-errno -fno-trapping-math -Wall -Wextra -Wno-unused-parameter"
objs=""
compile() { # source, object, extra flags
    $CC $FLAGS $3 -c "$1" -o "$2"
    objs="$objs $2"
}
for f in src/*.c src/*/*.c; do
    case $f in *window_x11.c) continue ;; esac
    compile "$f" "$OUT/obj/p_$(echo "$f" | tr / _).o" "-Ithird_party/clap/include -Isrc -I../engine/include -I../kit/include -I../sampler/include"
done
for f in ../engine/src/*.c ../engine/src/*/*.c; do
    compile "$f" "$OUT/obj/e_$(echo "${f#../engine/src/}" | tr / _).o" "-w -I../engine/include -I../engine/src"
done
for f in ../sampler/src/*.c; do compile "$f" "$OUT/obj/s_$(basename "$f").o" "-w -I../sampler/include -I../sampler/src"; done
for f in ../kit/src/*.c; do compile "$f" "$OUT/obj/k_$(basename "$f").o" "-w -I../kit/include -I../kit/src -I../sampler/include"; done
compile build/factory.c "$OUT/obj/factory.o" "-w -Isrc"
$CC -shared -o $OUT/Prismo.clap $objs -lgdi32 -luser32 -lcomdlg32 -static-libgcc -static -Wl,--exclude-all-symbols
$CC -O1 -std=c11 -Wall -Wno-unused-parameter -Ithird_party/clap/include tests/test_host.c -o $OUT/test_host.exe -lm -lpthread -static
$CC -O1 -std=c11 -Wall -Wno-unused-parameter -Ithird_party/clap/include tests/gui_test_win.c -o $OUT/gui_test_win.exe -lgdi32 -luser32 -lm -static
echo "$OUT/Prismo.clap"
