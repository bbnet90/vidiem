**English** | [Türkçe](README.tr.md)

# ViDiem

A video editor for Linux that works on your own computer. No account, no upload, no server.
Written in Rust; the graphics card draws everything. It is still young: please [report](https://github.com/bbnet90/vidiem/issues) what does not work.

![A film with a title, captions, transitions and music on the timeline](docs/images/timeline.jpg)

## What it does

- **Timeline:** a main track that closes its gaps, tracks above it for pictures and text, tracks below it for sound. Split, trim, snap, group, markers, undo.
- **Picture:** move, size, turn, crop, mix, animate with keys; colours, curves, single colours, LUT files (.cube), filters, effects, green screen, transitions. An *area* changes only one part of the picture, or works as a mask.
- **Movement:** speed curves, backwards, freeze, hold a shaking video still, let a text or an area follow a thing in the video. Texts, layers and sounds stay with their moment when you cut the main track.
- **People:** cut them out of the background, or keep them in sight when a wide video becomes a tall one. This runs on your computer.
- **Smooth slow motion:** the graphics card makes new pictures between those of the file.
- **Text and captions:** titles, SRT files, and captions made from the speech on your own computer, without the internet. The speech model (0.6 GB, or a small one with 0.2 GB) is downloaded once when you ask for it. If you already have faster-whisper with a model, ViDiem finds and uses that instead. If you prefer, [OpenRouter](https://openrouter.ai) does it with your own key; then the sound is sent there. Twelve looks let the words move while they are said.
- **AI, only if you want it:** with your own OpenRouter key, a language model translates or corrects the captions, marks the best moments and writes titles, a description and tags. Only the text of the captions is sent.
- **Sound:** fades, crossfades, tone, voice effects, noise removal, music that gets quieter under speech, even loudness, beats, voice recording. A faster clip keeps its pitch.
- **Export:** MP4 (H.264 or HEVC, AAC) up to 4K, only the sound, a part, or one picture. NVIDIA, Intel and AMD cards encode when their driver can; otherwise the processor does it. No watermark, no limits.
- **Safe projects:** saved while you work, with earlier versions every ten minutes; deleted projects can be brought back.
- English and Turkish.

Your videos are never changed or copied into the project.

| | |
|---|---|
| ![Transitions, with moving captions in the picture](docs/images/transitions.jpg) | ![Filters](docs/images/filters.jpg) |

The film in the pictures is the trailer of [Big Buck Bunny](https://peach.blender.org), © Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).

## Install

Download [ViDiem-linux-x86_64.tar.gz](https://github.com/bbnet90/vidiem/releases/latest/download/ViDiem-linux-x86_64.tar.gz), then:

```sh
tar xf ViDiem-linux-x86_64.tar.gz
sh vidiem/install.sh
```

No password is needed; it is installed for your user only. Open **ViDiem** from the app menu, or type `vidiem`. It brings its own FFmpeg.

| Needs | |
|---|---|
| Processor | 64-bit Intel or AMD, from about 2013 or newer |
| Graphics | a card or chip with Vulkan |
| System | as new as Ubuntu 22.04, Debian 12 or openSUSE Leap 16 |

Tried on Ubuntu 22.04 and 24.04, Debian 12, Fedora 43 and 45, Arch and openSUSE Leap 16; with real graphics cards only on Fedora (NVIDIA and Intel). AMD cards are not tried yet.

**Remove:** delete `~/.local/lib/vidiem`, `~/.local/bin/vidiem`, `~/.local/share/applications/io.github.bbnet90.ViDiem.desktop` and `~/.local/share/icons/hicolor/scalable/apps/io.github.bbnet90.ViDiem.svg`. Your projects, recordings, speech models and settings (with your OpenRouter key, if you gave one) are in `~/.local/share/vidiem`; delete that folder only if you want to lose them too.

**With [Command Center](https://github.com/bbnet90/command-center):** `command-center add vidiem`, then open ViDiem there. It asks before it downloads.

### Build it yourself

You need Rust, clang, and the development files of FFmpeg 9, ALSA, fontconfig, Wayland and libxkbcommon. Then run `sh native/install.sh`. Finding people needs `libonnxruntime.so` (ONNX Runtime) and `modnet.onnx` (MODNet) in `native/ai`; without them the rest works. Captions on your own computer need `vidiem-listen`: `sh native/listen/build.sh` builds it into the same folder, with [whisper.cpp](https://github.com/ggml-org/whisper.cpp); run the installer again afterwards. How the download is made: [native/package](native/package/README.md).

## Privacy

ViDiem opens only files on your computer and sends nothing by itself. It uses the internet for three things, each only when you ask: downloading a speech model (Hugging Face), captions through OpenRouter, and the AI panel. Your key is kept in `~/.local/share/vidiem/settings.json`, which only your user can read.

## Not there yet

Clips inside clips, taking the voice out of a song, text to speech, screen recording, Android.

## For developers

`cargo test --release` in `native` runs the tests. `core` holds the rules of editing, `engine` reads, draws, mixes and exports, `app` is the window.
The first version in TypeScript is in `src` and `linux`: [docs/architecture.md](docs/architecture.md).

[MIT licence](LICENSE). The download also contains FFmpeg built with x264 and x265, so as a whole it is under the GNU GPL, version 2 or later; the sources are next to it on the release page and all licence texts are in its folder `licenses`. The window uses egui (MIT/Apache-2.0), [Lucide](https://lucide.dev) icons (ISC) and the Inter typeface (OFL). Speech is recognised with whisper.cpp, the Whisper models of OpenAI and Silero VAD (all MIT).
