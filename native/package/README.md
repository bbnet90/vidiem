# The download for every Linux

`ViDiem-linux-x86_64.tar.gz` holds the program with its own FFmpeg, built on Debian 12 so that older systems can run it. Podman is only needed to build it, not to use it.

1. Make a work folder with `src`, `work` and `out/ai`, and copy these files into it.
2. Put the sources into `src`: `ffmpeg-9.0.3.tar.xz`, `x264.tar.xz`, `dav1d.tar.xz`, and the git tags `x265` 4.2, `svtav1` 4.3.0, `libva` 2.24.1, `nvh` (nv-codec-headers) n13.0.19.1, `vkh` (Vulkan-Headers), `shaderc` (with `utils/git-sync-deps`).
3. Build the image from `Containerfile`, then run in it, with the work folder on `/p`, `src` on `/src`, `work` on `/work`: `codecs.sh`, `ffmpeg.sh`, `listen.sh`, `app.sh` (needs the repository on `/vidiem`, cargo on `/cargo`, rustup on `/rustup`), and `native/listen/build.sh` with `VULKAN_ROOT=/work/vk`. `pack.sh` runs outside and also needs `libmp3lame.so.0`, `libbz2.so.1.0` and their two copyright files from the image in `work`, and `LGPL-2` from its `/usr/share/common-licenses`. Start it with `REPO=<this repository>`.

FFmpeg is built with x264 and x265, so the download as a whole is under the GPL; the sources above have to be offered next to it when it is published.
