#!/bin/sh
set -eu
V=/work/vk; mkdir -p $V /work/b
cmake -S /src/vkh -B /work/b/vkh -DCMAKE_INSTALL_PREFIX=$V >/dev/null && cmake --install /work/b/vkh >/dev/null
cmake -S /src/shaderc/third_party/spirv-headers -B /work/b/sh -DCMAKE_INSTALL_PREFIX=$V >/dev/null && cmake --install /work/b/sh >/dev/null
cmake -S /src/shaderc -B /work/b/shaderc -G Ninja -DCMAKE_BUILD_TYPE=Release -DSHADERC_SKIP_TESTS=ON -DSHADERC_SKIP_EXAMPLES=ON -DSPIRV_SKIP_TESTS=ON > /work/shaderc.log 2>&1
ninja -C /work/b/shaderc -j6 glslc_exe >> /work/shaderc.log 2>&1 || { tail -5 /work/shaderc.log; exit 1; }
mkdir -p $V/bin; cp /work/b/shaderc/glslc/glslc $V/bin/
echo glslc ok
