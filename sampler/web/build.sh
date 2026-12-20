#!/bin/sh
# Build the sampler demo: Prismo Sampler and host.c to WebAssembly, then one self-contained
# page, build/prismo-sampler-demo.html.
#
# Needs clang with the wasm32 target and a WASI libc (Debian/Ubuntu: apt install wasi-libc
# libclang-rt-18-dev-wasm32).
set -e
cd "$(dirname "$0")"
SYSROOT=${WASI_SYSROOT:-/usr}
INC=${WASI_INCLUDE:-/usr/include/wasm32-wasi}
LIBDIR=${WASI_LIBDIR:-/usr/lib/wasm32-wasi}
mkdir -p build
clang --target=wasm32-wasi --sysroot=$SYSROOT -isystem $INC -mexec-model=reactor -O2 -std=c11 \
  -I../include -I../src -L$LIBDIR -nodefaultlibs -Wl,--strip-all -Wl,--gc-sections \
  -o build/sampler.wasm host.c ../src/*.c -lc -lm "$(clang -print-resource-dir)/lib/wasi/libclang_rt.builtins-wasm32.a"
python3 -c "import base64;p=open('page.html').read();b=base64.b64encode(open('build/sampler.wasm','rb').read()).decode();open('build/prismo-sampler-demo.html','w').write(p.replace('%%WASM%%',b))"
echo "build/prismo-sampler-demo.html ($(wc -c < build/sampler.wasm) bytes of wasm)"
