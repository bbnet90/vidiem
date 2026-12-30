#!/bin/sh
set -eu
export PKG_CONFIG_PATH=/work/pre/lib/pkgconfig CARGO_HOME=/cargo CARGO_TARGET_DIR=/work/target RUSTFLAGS='-C link-arg=-Wl,-rpath,$ORIGIN/lib -C link-arg=-L/work/pre/lib' LD_LIBRARY_PATH=/work/pre/lib
export LIBCLANG_PATH=/usr/lib/llvm-14/lib
export PATH=$(ls -d /rustup/toolchains/*/bin | head -1):$PATH
cd /vidiem/native && cargo build --offline --locked --release -j 9 -p vidiem ${FEATURES:+--features $FEATURES} > /work/app.log 2>&1 || { grep -E "^error" -A12 /work/app.log | head -40; tail -5 /work/app.log; exit 1; }
echo app ok; objdump -T /work/target/release/vidiem | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1
