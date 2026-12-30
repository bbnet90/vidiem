#!/bin/sh
set -eu
P=/work/pre; export PKG_CONFIG_PATH=$P/lib/pkgconfig; cd /work/b
( [ -d svt-src ] || cp -r /src/svtav1 svt-src; cmake -S svt-src -B svt2 -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=$P -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=OFF -DBUILD_APPS=OFF -DBUILD_TESTING=OFF -DSVT_AV1_LTO=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON && ninja -C svt2 -j8 install ) > /work/svt.log 2>&1 || { tail -5 /work/svt.log; exit 1; }
mkdir -p ff && tar xf /src/ffmpeg-9.0.3.tar.xz -C ff --strip-components=1 && cd ff
./configure --prefix=$P --enable-shared --disable-static --disable-programs --disable-doc --disable-debug --disable-network --disable-autodetect --disable-avdevice \
  --enable-gpl --enable-zlib --enable-bzlib --enable-lzma --enable-libx264 --enable-libx265 --enable-libsvtav1 --enable-libmp3lame --enable-libdav1d \
  --enable-vaapi --enable-libdrm --enable-ffnvcodec --enable-nvenc --enable-nvdec --enable-cuvid --pkg-config-flags=--static --extra-cflags=-I$P/include --extra-ldflags="-L$P/lib" > /work/ffconf.log 2>&1 || { tail -5 /work/ffconf.log ffbuild/config.log; exit 1; }
make -j8 > /work/ff.log 2>&1 && make install >> /work/ff.log 2>&1 || { grep -iE "error|undefined" /work/ff.log | head; exit 1; }
for f in $P/lib/lib*.so.*.*.*; do patchelf --set-rpath '$ORIGIN' $f; strip --strip-unneeded $f; done
echo ffmpeg ok; objdump -p $P/lib/libavcodec.so | grep NEEDED
