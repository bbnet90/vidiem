#!/bin/bash
# Puts the built files together: ViDiem-linux-x86_64.tar.gz
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); repo=$HOME/Projeler/vidiem; reg=$(ls -d $HOME/.cargo/registry/src/*/ | head -1)
stage=$(mktemp -d "$here/stage-XXXX"); v=$stage/vidiem; mkdir -p $v/{lib,ai,licenses,app/assets}
strip -o $v/vidiem $here/work/target/release/vidiem; cp $repo/native/install.sh $v/; cp $repo/native/app/assets/icon.svg $v/app/assets/
for l in avcodec avformat avutil swscale swresample va va-drm avfilter; do n=$(objdump -p $here/work/pre/lib/lib$l.so | awk '/SONAME/{print $2}'); cp -L $here/work/pre/lib/$n $v/lib/$n; done
objdump -p $v/vidiem $v/lib/* | grep -q 'NEEDED.*avfilter' || find $v/lib -name 'libavfilter*' -delete
cp $here/work/{libmp3lame.so.0,libbz2.so.1.0} $v/lib/
A=$HOME/.local/lib/vidiem/ai; cp $A/{ggml-silero-v6.2.0.bin,libonnxruntime.so,modnet.onnx,*LICENSE*,*notices*} $v/ai/; cp $here/out/ai/vidiem-listen $v/ai/
L=$v/licenses; cp $repo/native/fonts/*LICENSE* $repo/native/app/assets/lucide-LICENSE.txt $L/
F=$here/work/b; cp $F/ff/COPYING.GPLv2 $L/FFmpeg-GPLv2.txt; cp $F/x264/COPYING $L/x264.txt; cp $here/src/x265/COPYING $L/x265.txt; cat $here/src/svtav1/LICENSE.md $here/src/svtav1/PATENTS.md > $L/SVT-AV1.txt; cp $F/dav1d/COPYING $L/dav1d.txt; cp $here/src/libva/COPYING $L/libva.txt; cp $here/work/lame-copyright $L/lame.txt; cp $here/work/bzip2-copyright $L/bzip2.txt
(cd $repo/native; PATH=$HOME/.cargo/bin:$PATH cargo tree --offline -p vidiem -e normal --prefix none --format '{p}' | awk '{print $1"-"substr($2,2)}' | sort -u) | while read c; do for f in "$reg$c"/{LICENSE,LICENCE,COPYING,UNLICENSE}*; do [ -f "$f" ] && { echo "======== $c: $(basename "$f")"; cat "$f"; echo; }; done; done > $L/rust-crates.txt || true
cat > $L/README.txt <<T
ViDiem's own code: MIT licence. The FFmpeg in "lib" was built with x264 and x265, so this download as a whole is under the GNU GPL, version 2 or later.
Sources used, unchanged: FFmpeg 9.0.3 (ffmpeg.org), x264 0.165.3223 0480cb0 (videolan.org), x265 4.2 (bitbucket.org/multicoreware/x265_git), SVT-AV1 4.3.0 (gitlab.com/AOMediaCodec/SVT-AV1), dav1d 1.6.0 (videolan.org), libva 2.24.1 (github.com/intel/libva), LAME 3.100 (lame.sourceforge.net).
T
cat > $v/README.txt <<T
ViDiem $(grep -m1 '^version' $repo/native/Cargo.toml | cut -d'"' -f2)

Install (for your user only, no password):   sh install.sh
Then open ViDiem from the app menu, or type: vidiem
Remove: delete ~/.local/lib/vidiem, ~/.local/bin/vidiem and ~/.local/share/applications/io.github.bbnet90.ViDiem.desktop
        Your projects stay in ~/.local/share/vidiem.
Needs: a 64-bit Intel or AMD processor from about 2013 or newer, a graphics card with Vulkan, and a system as new as Debian 12, Ubuntu 24.04 or Fedora 38.

Kurulum (yalnızca senin kullanıcın için, parola istemez): sh install.sh
T
tar --sort=name --owner=0 --group=0 --numeric-owner -C $stage -czf $here/ViDiem-linux-x86_64.tar.gz vidiem
echo "from the system: $(objdump -p $v/vidiem $v/lib/* $v/ai/vidiem-listen $v/ai/*.so | awk "/NEEDED/{print \$2}" | sort -u | while read n; do [ -e $v/lib/$n ] || echo -n "$n "; done)"
echo $stage; ls -la $here/*.tar.gz; du -sh $v/*; for f in $v/vidiem $v/lib/* $v/ai/vidiem-listen $v/ai/*.so; do echo "$(basename $f) $(objdump -T $f | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)"; done
grep -c "$HOME" $v/vidiem $v/lib/* $v/ai/vidiem-listen | grep -v ":0" || echo "no home paths"; wc -l $L/rust-crates.txt
