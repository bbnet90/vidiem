// Opens video, sound and pictures and hands out frames, small pictures and sound.
import { ALL_FORMATS, AudioBufferSink, BlobSource, CanvasSink, CustomSource, Input, VideoSampleSink, type InputAudioTrack, type InputVideoTrack, type VideoSample } from "mediabunny"
import { call, imageAddress, readPart, type PickedFile } from "./host"
import { newId, type Id, type Source } from "./types"

/** Only in tests and in a browser: the files behind made-up paths. */
export const localFiles = new Map<string, Blob>()

export class Opened {
    input: Input | null = null
    video: InputVideoTrack | null = null
    audio: InputAudioTrack | null = null
    frames: VideoSampleSink | null = null
    sound: AudioBufferSink | null = null
    picture: ImageBitmap | null = null
    turned = false
    close(): void { this.input?.dispose(); this.picture?.close() }
}

const files = new Map<Id, Promise<Opened>>()

function sourceOf(path: string, size: number): BlobSource | CustomSource {
    const blob = localFiles.get(path)
    return blob ? new BlobSource(blob) : new CustomSource({ getSize: () => size, read: (from, to) => readPart(path, from, to), prefetchProfile: "fileSystem" })
}
async function openPicture(path: string): Promise<ImageBitmap> {
    const blob = localFiles.get(path), image = new Image(), url = blob ? URL.createObjectURL(blob) : imageAddress(path)
    image.src = url
    try { await image.decode() } finally { if (blob) URL.revokeObjectURL(url) }
    // SVG files without a size, and photos larger than a texture may be
    const w = image.naturalWidth || 1024, h = image.naturalHeight || 1024, small = Math.min(1, 4096 / Math.max(w, h))
    return createImageBitmap(image, { resizeWidth: Math.round(w * small), resizeHeight: Math.round(h * small), resizeQuality: "high", premultiplyAlpha: "premultiply" })
}
async function openFile(kind: Source["kind"], path: string, size: number): Promise<Opened> {
    const o = new Opened()
    if (kind === "image") { o.picture = await openPicture(path); return o }
    o.input = new Input({ formats: ALL_FORMATS, source: sourceOf(path, size) })
    try {
        if (kind === "video") {
            o.video = await o.input.getPrimaryVideoTrack()
            if (o.video && await o.video.canDecode()) { o.frames = new VideoSampleSink(o.video); o.turned = await o.video.getRotation() !== 0 }
        }
        o.audio = await o.input.getPrimaryAudioTrack()
        if (o.audio && await o.audio.canDecode()) o.sound = new AudioBufferSink(o.audio)
        return o
    } catch (error) { o.close(); throw error }
}
/** The opened file of a source, opened once. */
export function open(source: Source): Promise<Opened> {
    let file = files.get(source.id)
    if (!file) {
        file = openFile(source.kind, source.path, source.size)
        files.set(source.id, file)
        file.catch(() => files.delete(source.id))
    }
    return file
}
/** Light copies of heavy videos, only for looking at them while editing. The export always reads the original. */
const copies = new Map<Id, Source | null>()
export const heavy = (s: Source): boolean => s.kind === "video" && s.width * s.height * Math.max(24, s.fps) > 1920 * 1200 * 61
export const light = (s: Source): Source => copies.get(s.id) ?? s
/** Asks for the light copy of a heavy video. True once, when it can be used from now on. */
export async function lighten(s: Source): Promise<boolean> {
    if (!heavy(s) || copies.has(s.id)) return false
    copies.set(s.id, null)
    const file = await call("smallCopy", { path: s.path }).catch(() => null)
    if (!file || !copies.has(s.id)) return false
    copies.set(s.id, { ...s, id: s.id + ":light", path: file.path, size: file.size }); sinks.delete(s.id)
    return true
}
export function closeAll(): void {
    copies.clear()
    for (const f of files.values()) f.then(o => o.close(), () => undefined)
    files.clear(); peaks.clear(); small.clear(); waiting.clear(); sinks.clear()
}

const PICTURES = /\.(png|jpe?g|webp|gif|bmp|svg|avif)$/i
/** What a file is. Throws a clear message when it cannot be used. */
export async function readSource(file: PickedFile): Promise<Source> {
    const base = { id: newId(), name: file.name, path: file.path, size: file.size, duration: 0, width: 0, height: 0, fps: 0, hasAudio: false }
    if (PICTURES.test(file.name)) {
        let o: Opened
        try { o = await openFile("image", file.path, file.size) } catch { throw new Error(`${file.name}: this picture cannot be opened`) }
        const s: Source = { ...base, kind: "image", width: o.picture!.width, height: o.picture!.height }
        files.set(s.id, Promise.resolve(o))
        return s
    }
    let o: Opened
    try { o = await openFile("video", file.path, file.size) } catch { throw new Error(`${file.name}: this file type cannot be opened`) }
    if (o.video && !o.frames) { o.close(); throw new Error(`${file.name}: this computer cannot play the video format ${o.video.codec ?? "?"}`) }
    if (!o.frames && !o.sound) { o.close(); throw new Error(`${file.name}: no video or sound found in it`) }
    const duration = await o.input!.computeDuration(), s: Source = { ...base, kind: o.frames ? "video" : "audio", duration, hasAudio: !!o.sound }
    if (o.video && o.frames) {
        s.width = await o.video.getDisplayWidth(); s.height = await o.video.getDisplayHeight()
        s.fps = Math.round((await o.video.computePacketStats(120)).averagePacketRate * 100) / 100
    }
    files.set(s.id, Promise.resolve(o))
    return s
}

export type FrameImage = VideoFrame | ImageBitmap | HTMLCanvasElement | OffscreenCanvas
/** Frames of one clip. While playing it decodes ahead; otherwise it fetches single frames, and only the newest wish counts. */
export class FrameReader {
    image: FrameImage | null = null
    version = 0
    shown = -1
    #source: Source
    #queue: VideoSample[] = []
    #run = 0
    #ended = false
    #wish: number | null = null
    #busy = false
    #canvas: OffscreenCanvas | null = null
    onFrame: () => void = () => undefined

    constructor(source: Source) { this.#source = source }

    #show(sample: VideoSample): void {
        try {
            let next: FrameImage
            if (sample.rotation) {
                // A turned phone video: the drawing code expects it the right way up
                next = this.#canvas ??= new OffscreenCanvas(sample.displayWidth, sample.displayHeight)
                sample.draw(next.getContext("2d")!, 0, 0, next.width, next.height)
            } else next = sample.toVideoFrame()
            if (this.image instanceof VideoFrame) this.image.close()
            this.image = next; this.shown = sample.timestamp; this.version++
        } finally { sample.close() }
    }
    /** A single frame. Resolves when this frame or a newer wish is shown. */
    async still(time: number): Promise<void> {
        this.stop()
        this.#wish = time
        if (this.#busy) return
        this.#busy = true
        try {
            const file = await open(this.#source)
            if (this.#wish === null) return
            if (file.picture) { this.#wish = null; if (this.image !== file.picture) { this.image = file.picture; this.version++; this.onFrame() } return }
            while (this.#wish !== null && file.frames) {
                const at: number = this.#wish
                this.#wish = null
                const run = this.#run
                const sample = await file.frames.getSample(Math.max(at, await file.video!.getFirstTimestamp()))
                if (!sample) continue
                // A newer wish may already wait: this frame is still shown, so that dragging the playhead moves the picture
                if (sample.timestamp === this.shown || (run !== this.#run && this.#wish === null)) { sample.close(); continue }
                this.#show(sample); this.onFrame()
            }
        } finally { this.#busy = false }
    }
    /** Decodes ahead from this moment. */
    async play(from: number): Promise<void> {
        this.stop()
        const run = this.#run
        this.#ended = false
        const file = await open(this.#source)
        if (run !== this.#run) return
        if (file.picture) return void this.still(0)
        if (!file.frames) return
        try {
            for await (const sample of file.frames.samples(from)) {
                if (run !== this.#run) { sample.close(); return }
                this.#queue.push(sample)
                while (this.#queue.length >= 6 && run === this.#run) await new Promise(r => setTimeout(r, 4))
                if (run !== this.#run) return
            }
        } finally { if (run === this.#run) this.#ended = true }
    }
    /** Shows the newest decoded frame for this moment. False: decoding is behind. */
    advance(time: number): boolean {
        let next: VideoSample | undefined
        while (this.#queue[0] && this.#queue[0].timestamp <= time + 1e-4) { next?.close(); next = this.#queue.shift() }
        if (next) this.#show(next)
        return this.#ended || this.#queue.length > 0 || this.image === null
    }
    stop(): void { this.#run++; this.#wish = null; for (const s of this.#queue) s.close(); this.#queue = [] }
    /** Every frame in order, for the export. */
    async *all(times: number[]): AsyncGenerator<void, void, unknown> {
        this.stop()
        const file = await open(this.#source)
        if (file.picture || !file.frames) { this.image = file.picture; this.version++; for (const _ of times) yield; return }
        const first = await file.video!.getFirstTimestamp()
        for await (const sample of file.frames.samplesAtTimestamps(times.map(t => Math.max(first, t)))) {
            if (sample) { if (sample.timestamp !== this.shown || !this.image) this.#show(sample); else sample.close() }
            yield
        }
    }
    dispose(): void { this.stop(); if (this.image instanceof VideoFrame) this.image.close(); this.image = null }
}

// Loudest values for drawing a sound, 50 a second, 0 to 1
export const PEAKS = 50
const peaks = new Map<Id, Promise<Float32Array>>()
export function soundPeaks(source: Source): Promise<Float32Array> {
    let p = peaks.get(source.id)
    if (!p) peaks.set(source.id, p = (async () => {
        const out = new Float32Array(Math.ceil(source.duration * PEAKS) + 1), { sound } = await open(source)
        if (!sound) return out
        for await (const { buffer, timestamp } of sound.buffers()) {
            const data = buffer.getChannelData(0), rate = buffer.sampleRate
            for (let i = 0; i < data.length; i += 2) {
                const n = Math.floor((timestamp + i / rate) * PEAKS), v = Math.abs(data[i]!)
                if (n >= 0 && n < out.length && v > out[n]!) out[n] = v
            }
        }
        return out
    })())
    return p
}

// Small pictures for the bin and the timeline, one after the other so that playing stays smooth
const small = new Map<string, HTMLCanvasElement | OffscreenCanvas | null>()
const waiting = new Map<string, (() => void)[]>()
const sinks = new Map<Id, CanvasSink>()
let line: Promise<unknown> = Promise.resolve()
export const THUMB_HEIGHT = 64
/** The small picture near this second, or null while it is being made: then `ready` is called. */
export function thumbnail(source: Source, time: number, ready: () => void): HTMLCanvasElement | OffscreenCanvas | null {
    const second = source.kind === "image" ? 0 : Math.max(0, Math.round(Math.min(time, source.duration - .05) * 2) / 2), key = source.id + "@" + second, known = small.get(key)
    if (known) return known
    waiting.set(key, [...(waiting.get(key) ?? []), ready])
    if (known === null) return null
    small.set(key, null)
    line = line.then(async () => {
        const from = light(source), file = await open(from), width = Math.max(8, Math.round(THUMB_HEIGHT * source.width / source.height))
        const c = new OffscreenCanvas(width, THUMB_HEIGHT), g = c.getContext("2d")!
        if (file.picture) g.drawImage(file.picture, 0, 0, width, THUMB_HEIGHT)
        else if (file.video) {
            let sink = sinks.get(from.id)
            if (!sink) sinks.set(from.id, sink = new CanvasSink(file.video, { width, height: THUMB_HEIGHT, fit: "fill" }))
            const found = await sink.getCanvas(Math.max(second, await file.video.getFirstTimestamp()))
            if (!found) return
            g.drawImage(found.canvas, 0, 0)
        }
        small.set(key, c)
        const asked = waiting.get(key) ?? []
        waiting.delete(key)
        for (const f of asked) f()
        if (small.size > 3000) small.delete(small.keys().next().value!)
    }).catch(() => undefined)
    return null
}
