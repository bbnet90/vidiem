# ViDiem

A video editor for Linux that works on your own computer. No account, no upload, no server.
Version 0.5.0 is written in Rust and draws everything on the graphics card. It is still a test version.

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

## Install

It needs Rust to build, the FFmpeg 9 and ALSA libraries of your system, and a graphics card with Vulkan.

```sh
sh native/install.sh
```

Then open ViDiem from the app menu, or type `vidiem`. Recording needs `pw-record` (PipeWire). Finding people needs `libonnxruntime.so` (ONNX Runtime) and `modnet.onnx` (MODNet) in `native/ai`; without them the rest works. Captions on your own computer need `vidiem-listen`: `sh native/listen/build.sh` builds it into the same folder, with [whisper.cpp](https://github.com/ggml-org/whisper.cpp).

## Not there yet

Clips inside clips, taking the voice out of a song, text to speech, screen recording, Android.

## For developers

`cargo test --release` in `native` runs the tests. `core` holds the rules of editing, `engine` reads, draws, mixes and exports, `app` is the window.
The first version in TypeScript is in `src` and `linux`: [docs/architecture.md](docs/architecture.md).

MIT licence. The window uses egui (MIT/Apache-2.0), [Lucide](https://lucide.dev) icons (ISC) and the Inter typeface (OFL). Speech is recognised with whisper.cpp, the Whisper models of OpenAI and Silero VAD (all MIT).
