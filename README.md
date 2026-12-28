# ViDiem

A video editor for Linux that works on your own computer. No account, no upload, no server.
Version 0.1.0 is a first prototype.

## What it does

- **Timeline:** a main track that closes its gaps, tracks above it for pictures and text, tracks below it for sound. Split, trim, snap, copy, undo.
- **Picture:** move, size, turn, crop, mix, animate with keys; colours, filters, green screen, 12 transitions. An *area* changes the colours of only one part of the picture, or works as a mask.
- **Text and captions:** titles, SRT files, and captions made from the speech through [OpenRouter](https://openrouter.ai) with your own key. Only the sound is sent, and only when you ask for it.
- **Sound:** fades, noise removal, music that gets quieter under speech, even loudness, voice recording. A faster clip keeps its pitch.
- **Export:** MP4 (H.264 and AAC) up to 4K, only the sound (M4A), a part, or one picture (PNG).
- English and Turkish.

Your videos are never changed or copied into the project. Heavy videos get a small working copy in `~/.cache/vidiem`; the export always reads the original.

## Install

It needs Node.js to build, and WebKitGTK 6.0, libadwaita and PyGObject to run. The installer names what is missing.

```sh
npm install
npm run build
sh linux/install.sh
```

Then open ViDiem from the app menu, or type `vidiem`. Recording needs `pw-record` (PipeWire). Light copies need `ffmpeg`.

## Not there yet

Speed curves, reverse, markers, stabilising, a background remover for video, following a face, stickers and ready templates, Android.

## For developers

`npm test` runs the tests of the editing rules, captions and sound. `python3 tests/window.py tests/flow.js FOLDER` runs a test inside the real window; FOLDER holds the test videos.
How the parts fit together: [docs/architecture.md](docs/architecture.md).

MIT licence. It uses [Mediabunny](https://mediabunny.dev) (MPL-2.0), [Lucide](https://lucide.dev) icons (ISC) and the Inter typeface (OFL).
