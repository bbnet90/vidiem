#!/bin/sh
# Inside Debian 12: builds the codecs as static libraries into /work/pre
set -eu
P=/work/pre; mkdir -p $P /work/b; export PKG_CONFIG_PATH=$P/lib/pkgconfig
cd /work/b
one() { name=$1; shift; ( "$@" ) > /work/$name.log 2>&1 && echo "$name ok" || { echo "$name FAILED"; tail -15 /work/$name.log; return 1; }; }
x264() { mkdir -p x264 && tar xf /src/x264.tar.xz -C x264 --strip-components=1 && cd x264 && ./configure --prefix=$P --enable-static --enable-pic --disable-cli --disable-opencl && make -j3 && make install; }
x265() { cmake -S /src/x265/source -B x265 -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=$P -DENABLE_SHARED=OFF -DENABLE_CLI=OFF -DENABLE_PIC=ON -DENABLE_LIBNUMA=OFF && ninja -C x265 -j4 install; }
svt() { cmake -S /src/svtav1 -B svt -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=$P -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=OFF -DBUILD_APPS=OFF -DBUILD_TESTING=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON && ninja -C svt -j4 install; }
dav1d() { mkdir -p dav1d && tar xf /src/dav1d.tar.xz -C dav1d --strip-components=1 && cd dav1d && meson setup o --prefix=$P --libdir=lib --buildtype=release --default-library=static -Denable_tools=false -Denable_tests=false && ninja -C o -j3 install; }
va() { cp -r /src/libva va && cd va && meson setup o --prefix=$P --libdir=lib --buildtype=release -Dwith_x11=no -Dwith_glx=no -Dwith_wayland=no -Dwith_win32=no -Ddriverdir=/usr/lib64/dri:/usr/lib64/dri-nonfree:/usr/lib/x86_64-linux-gnu/dri:/usr/lib/dri && ninja -C o install; }
nv() { cp -r /src/nvh nv && make -C nv PREFIX=$P install; }
one x264 x264 & a=$!; one x265 x265 & b=$!; one svt svt & c=$!; one dav1d dav1d & d=$!; one va va & e=$!; one nv nv & f=$!
for p in $a $b $c $d $e $f; do wait $p; done
