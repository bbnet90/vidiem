# ViDiem: how it is built

One TypeScript app in a window (Linux: WebKitGTK 6 with a small Python program). No server, no account.

- **Why WebCodecs:** the window's own engine decodes and encodes H.264, HEVC, VP9, AV1 and AAC (measured 29 Dec 2026: Full HD encoding at 105-119 fps). Preview and export draw with the same code, so they look the same. The same code can run in Android's WebView later.
- **mediabunny** (MPL-2.0) reads and writes MP4, MOV, MKV, WebM, MP3, WAV.

| File | Job |
|---|---|
| `src/types.ts` | the saved project, shared names |
| `src/edit.ts` | every change to a project: pure functions, a new project comes back |
| `src/store.ts` | current project, undo, selection, playhead; tells the parts what changed |
| `src/compositor.ts`, `src/looks.ts` | draws one moment of the project with WebGL2 |
| `src/text.ts` | draws a text into a picture |
| `src/media.ts` | opens files, frames, thumbnails, waveforms |
| `src/player.ts`, `src/audio.ts` | playing in step with the sound clock; mixing |
| `src/export.ts` | MP4 |
| `src/captions.ts` | SRT, speech to text through OpenRouter |
| `src/host.ts` | asks the window program for files, saving, settings |
| `src/ui/` | bin, player, inspector, timeline, dialogs |
| `linux/vidiem.py` | window, files, autosave |

Rules: only `edit.ts` changes a project; no part of `ui/` draws video; times are seconds.
