#!/bin/sh
# Build the kit demo: Prismo Kit (with the sampler inside) and host.c to WebAssembly, then
# one self-contained page, build/prismo-kit-demo.html. Needs clang's wasm32 target and a
# WASI libc, as ../../sampler/web/build.sh does.
set -e
cd "$(dirname "$0")"
SYSROOT=${WASI_SYSROOT:-/usr}
INC=${WASI_INCLUDE:-/usr/include/wasm32-wasi}
LIBDIR=${WASI_LIBDIR:-/usr/lib/wasm32-wasi}
S=../../sampler
mkdir -p build
clang --target=wasm32-wasi --sysroot=$SYSROOT -isystem $INC -mexec-model=reactor -O2 -std=c11 \
  -I../include -I../src -I$S/include -I$S/src -L$LIBDIR -nodefaultlibs -Wl,--strip-all -Wl,--gc-sections \
  -o build/kit.wasm host.c ../src/*.c $S/src/*.c -lc -lm "$(clang -print-resource-dir)/lib/wasi/libclang_rt.builtins-wasm32.a"
python3 -c "import base64;p=open('page.html').read();b=base64.b64encode(open('build/kit.wasm','rb').read()).decode();open('build/prismo-kit-demo.html','w').write(p.replace('%%WASM%%',b))"
echo "build/prismo-kit-demo.html ($(wc -c < build/kit.wasm) bytes of wasm)"
