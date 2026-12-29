#!/bin/sh
# Builds vidiem-listen, the program that recognises speech, and puts it into the folder given (default: ../ai).
# Needs git, cmake, g++, curl and, for the graphics card: glslc, vulkan-headers, spirv-headers, vulkan-loader-devel.
#   VULKAN_ROOT=/folder/usr   if those four are unpacked somewhere instead of installed
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/../ai}
work=${WORK:-$here/../target/listen}
version=v1.9.6
mkdir -p "$work" "$out"
[ -d "$work/whisper.cpp" ] || git clone -q --depth 1 -b $version https://github.com/ggml-org/whisper.cpp "$work/whisper.cpp"
set --
flags=
library=-lvulkan
if [ -n "${VULKAN_ROOT:-}" ]; then
    PATH=$VULKAN_ROOT/bin:$PATH
    library=$(ls /usr/lib64/libvulkan.so.1 /usr/lib/*/libvulkan.so.1 2>/dev/null | head -1)
    flags=-I$VULKAN_ROOT/include
    set -- -DVulkan_INCLUDE_DIR="$VULKAN_ROOT/include" -DVulkan_LIBRARY="$library" -DVulkan_GLSLC_EXECUTABLE="$VULKAN_ROOT/bin/glslc" -DSPIRV-Headers_DIR="$(dirname "$(find "$VULKAN_ROOT" -name SPIRV-HeadersConfig.cmake | head -1)")"
fi
# Not for this processor only: every one since about 2013 (AVX2) can run it
cmake -S "$work/whisper.cpp" -B "$work/out" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DGGML_BMI2=ON \
    -DGGML_OPENMP=OFF -DGGML_VULKAN=ON -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=OFF -DWHISPER_BUILD_SERVER=OFF -DCMAKE_CXX_FLAGS="$flags" "$@" > "$work/cmake.log"
cmake --build "$work/out" -j "$(($(nproc) * 3 / 4))" --target whisper > "$work/build.log" 2>&1 || { tail -20 "$work/build.log" >&2; exit 1; }
lib() { find "$work/out" -name "$1" | head -1; }
g++ -O2 -std=c++17 -Wall -I"$work/whisper.cpp/include" -I"$work/whisper.cpp/ggml/include" "$here/listen.cpp" -o "$out/vidiem-listen.new" \
    "$(lib libwhisper.a)" "$(lib libggml.a)" "$(lib libggml-vulkan.a)" "$(lib libggml-cpu.a)" "$(lib libggml-base.a)" "$library" -lpthread -ldl
strip "$out/vidiem-listen.new"
mv -f "$out/vidiem-listen.new" "$out/vidiem-listen"
cp "$work/whisper.cpp/LICENSE" "$out/whisper.cpp-LICENSE"
# The small file that knows where somebody speaks (Silero VAD, MIT)
voices=$out/ggml-silero-v6.2.0.bin
[ -f "$voices" ] || curl -sfL -o "$voices" https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v6.2.0.bin
echo "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987  $voices" | sha256sum -c --quiet
echo "Built $out/vidiem-listen"
