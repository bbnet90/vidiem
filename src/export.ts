// Makes the finished video. Every frame is drawn by the same code as the preview, only in full size.
import { AudioSample, AudioSampleSource, CanvasSource, Mp4OutputFormat, Output, StreamTarget, canEncodeVideo } from "mediabunny"
import { mix, RATE, soundClips } from "./audio"
import { Compositor } from "./compositor"
import { projectDuration } from "./edit"
import { FrameReader } from "./media"
import { frameTime, pairsAt, Scene } from "./scene"
import type { Clip, Id, Project } from "./types"

export interface ExportOptions { height: number; fps: number; quality: "small" | "normal" | "high"; only?: "sound"; from?: number; to?: number }
export interface Sink { write(position: number, data: Uint8Array<ArrayBuffer>): Promise<void> }

/** Width and height for a wished height of the shorter side, always even. */
export function exportSize(p: Project, short: number): [number, number] {
    const f = short / Math.min(p.width, p.height)
    return [Math.round(p.width * f / 2) * 2, Math.round(p.height * f / 2) * 2]
}
export function bitrate(w: number, h: number, fps: number, quality: ExportOptions["quality"]): number {
    return Math.round(w * h * Math.pow(fps / 30, .6) * { small: 2, normal: 4, high: 8 }[quality])
}
const PACKET = 1024, SECONDS = PACKET * 48 / RATE // whole packets, so that none is torn at a border
export class Stopped extends Error { }

export async function exportVideo(p: Project, o: ExportOptions, sink: Sink, progress: (part: number) => void, stop: AbortSignal): Promise<void> {
    const from = o.from ?? 0, to = Math.min(o.to ?? Infinity, projectDuration(p)), frames = Math.max(1, Math.round((to - from) * o.fps)), [w, h] = exportSize(p, o.height)
    const rate = bitrate(w, h, o.fps, o.quality), pictures = o.only !== "sound"
    if (pictures && !await canEncodeVideo("avc", { width: w, height: h, bitrate: rate })) throw new Error(`This computer cannot make H.264 video in ${w} × ${h}`)
    const canvas = new OffscreenCanvas(w, h), compositor = new Compositor(canvas), scene = new Scene()
    compositor.resize(w, h)
    const output = new Output({ format: new Mp4OutputFormat({ fastStart: false }), target: new StreamTarget(new WritableStream({ write: c => sink.write(c.position, c.data) }), { chunked: true, chunkSize: 4 << 20 }) })
    const video = new CanvasSource(canvas, { codec: "avc", bitrate: rate, keyFrameInterval: 2, latencyMode: "quality", hardwareAcceleration: "no-preference" })
    if (pictures) output.addVideoTrack(video, { frameRate: o.fps })
    const withSound = soundClips(p, from, to).length > 0, sound = new AudioSampleSource({ codec: "aac", bitrate: 192000 })
    if (withSound) output.addAudioTrack(sound)
    if (!pictures && !withSound) throw new Error("There is no sound in this part")

    const time = (n: number): number => from + (n + .001) / o.fps
    // First which frames every clip needs, then each clip is decoded once from front to back
    const wishes = new Map<Id, { clip: Clip; times: number[] }>()
    const sources = new Map(p.sources.map(s => [s.id, s]))
    const seen = (n: number): Clip[] => pairsAt(p, time(n)).flatMap(x => x.next ? [x.clip, x.next] : [x.clip]).filter(c => c.kind !== "text")
    if (pictures) for (let n = 0; n < frames; n++) for (const clip of seen(n)) {
        const source = sources.get(clip.source!)
        if (!source) continue
        const wish = wishes.get(clip.id) ?? { clip, times: [] }
        wish.times.push(frameTime(clip, source, time(n))); wishes.set(clip.id, wish)
    }
    const readers = new Map<Id, { reader: FrameReader; steps: AsyncGenerator<void, void, unknown>; left: number }>()
    const inner = new AbortController(), onStop = (): void => inner.abort()
    stop.addEventListener("abort", onStop); if (stop.aborted) onStop()
    const checkStop = (): void => { if (inner.signal.aborted) throw new Stopped("Stopped") }
    try {
        await output.start()
        const addSound = async (): Promise<void> => {
            for (let at = from; at < to; at += SECONDS) {
                checkStop()
                if (!pictures) progress((at - from) / (to - from))
                const [left, right] = await mix(p, at, Math.min(to, at + SECONDS))
                if (!left.length) continue
                // One AAC packet at a time: WebKitGTK gives all packets of a longer piece the same time
                for (let i = 0; i < left.length; i += PACKET) {
                    const n = Math.min(PACKET, left.length - i), data = new Float32Array(n * 2)
                    data.set(left.subarray(i, i + n)); data.set(right.subarray(i, i + n), n)
                    const sample = new AudioSample({ data, format: "f32-planar", numberOfChannels: 2, sampleRate: RATE, timestamp: at - from + i / RATE })
                    try { await sound.add(sample) } finally { sample.close() }
                }
            }
            sound.close()
        }
        const addPictures = async (): Promise<void> => {
            let breath = performance.now()
            for (let n = 0; n < frames; n++) {
                checkStop()
                await Promise.all(seen(n).map(async c => {
                    let r = readers.get(c.id)
                    const wish = wishes.get(c.id)
                    if (!wish) return
                    if (!r) { const reader = new FrameReader(sources.get(c.source!)!); readers.set(c.id, r = { reader, steps: reader.all(wish.times), left: wish.times.length }) }
                    await r.steps.next(); r.left--
                }))
                if (compositor.lost) throw new Error("The graphics card stopped answering. Try again.")
                compositor.draw(scene.items(p, time(n), w, h, c => readers.get(c.id)?.reader ?? null), p.background, time(n))
                await video.add(n / o.fps, 1 / o.fps)
                for (const [id, r] of readers) if (r.left <= 0) { await r.steps.return(); r.reader.dispose(); compositor.forget(id); readers.delete(id) }
                progress((n + 1) / frames)
                if (performance.now() - breath > 40) { await new Promise(r => setTimeout(r)); breath = performance.now() } // keeps the window alive
            }
            video.close()
        }
        const both = [...(pictures ? [addPictures()] : []), ...(withSound ? [addSound()] : [])]
        try { await Promise.all(both) } catch (error) { inner.abort(); await Promise.allSettled(both); throw error }
        await output.finalize()
    } catch (error) {
        if (output.state !== "finalized") await output.cancel().catch(() => undefined)
        throw error
    } finally {
        stop.removeEventListener("abort", onStop)
        for (const r of readers.values()) { await r.steps.return().catch(() => undefined); r.reader.dispose() }
        compositor.dispose()
    }
}

/** One moment of the video in full size, as a PNG file. */
export async function exportPicture(p: Project, time: number, short: number): Promise<Blob> {
    const [w, h] = exportSize(p, short), canvas = new OffscreenCanvas(w, h), compositor = new Compositor(canvas), readers = new Map<Id, FrameReader>()
    compositor.resize(w, h)
    try {
        for (const x of pairsAt(p, time)) for (const c of x.next ? [x.clip, x.next] : [x.clip]) {
            const source = p.sources.find(s => s.id === c.source)
            if (c.kind === "text" || !source) continue
            const reader = new FrameReader(source); readers.set(c.id, reader)
            await reader.still(frameTime(c, source, time))
        }
        compositor.draw(new Scene().items(p, time, w, h, c => readers.get(c.id) ?? null), p.background, time)
        return await canvas.convertToBlob({ type: "image/png" })
    } finally { for (const r of readers.values()) r.dispose(); compositor.dispose() }
}
