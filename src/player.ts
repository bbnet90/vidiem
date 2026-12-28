// Shows the moment under the playhead and plays in step with the sound.
import { mix, RATE } from "./audio"
import { Compositor } from "./compositor"
import { light, FrameReader } from "./media"
import { frameTime, pairsAt, Scene } from "./scene"
import type { Store } from "./store"
import { clipEnd, type Clip, type Id, type Project } from "./types"

const BLOCK = .5 // seconds of sound that are mixed at once
const AHEAD = 1.5
const PREPARE = .7 // seconds before a clip starts that its frames are decoded

export class Player {
    readonly scene = new Scene()
    canvas: HTMLCanvasElement
    #compositor: Compositor
    #store: Store
    #readers = new Map<Id, { reader: FrameReader; playing: boolean }>()
    #audio: AudioContext | null = null
    #run = 0
    #sounds: AudioBufferSourceNode[] = []
    #wanted = false
    #gone = false
    /** Frames drawn, and frames that came too late, since playing started. */
    drawn = 0
    late = 0

    constructor(store: Store, canvas: HTMLCanvasElement) {
        this.#store = store; this.canvas = canvas; this.#compositor = this.#start()
        store.on("project", () => { this.#clean(); if (store.playing) this.#restart(); else this.refresh() })
        store.on("time", () => { if (!store.playing) this.refresh() })
    }
    /** Largest side of the preview. The export always uses the full size. */
    size(limit: number): void {
        const p = this.#store.project, f = Math.min(1, limit / Math.max(p.width, p.height))
        const w = Math.round(p.width * f / 2) * 2, h = Math.round(p.height * f / 2) * 2
        if (w === this.canvas.width && h === this.canvas.height) return
        // A new canvas instead of a new size: see Compositor.resize
        const canvas = this.canvas.cloneNode() as HTMLCanvasElement
        canvas.width = w; canvas.height = h
        this.#compositor.dispose(); this.canvas.replaceWith(canvas); this.canvas = canvas
        this.#compositor = this.#start()
        if (this.#store.playing) this.drawNow(this.#store.time); else this.refresh()
    }
    #start(): Compositor { const c = new Compositor(this.canvas); c.resize(this.canvas.width, this.canvas.height); return c }
    #reader(c: Clip): FrameReader | null {
        const known = this.#readers.get(c.id)
        if (known) return known.reader
        const source = this.#store.project.sources.find(s => s.id === c.source)
        if (!source || source.kind === "audio") return null
        const reader = new FrameReader(light(source))
        reader.onFrame = () => { if (!this.#store.playing) this.#draw() }
        this.#readers.set(c.id, { reader, playing: false })
        return reader
    }
    #clean(): void {
        const clips = new Set(this.#store.project.tracks.flatMap(t => t.clips.map(c => c.id)))
        for (const [id, r] of this.#readers) if (!clips.has(id)) { r.reader.dispose(); this.#readers.delete(id); this.#compositor.forget(id) }
    }
    /** Keeps only readers near the playhead: every decoder costs memory. */
    #trim(near: Set<Id>): void {
        if (this.#readers.size <= 8) return
        for (const [id, r] of this.#readers) if (!near.has(id)) { r.reader.dispose(); this.#readers.delete(id); this.#compositor.forget(id) }
    }
    /** The clip under the playhead stays visible at the very end. */
    get #moment(): number { const { time, duration, project } = this.#store; return Math.max(0, Math.min(time, duration - .5 / project.fps)) }
    refresh(): void {
        const time = this.#moment, near = new Set<Id>()
        for (const { clip, next } of pairsAt(this.#store.project, time)) for (const c of next ? [clip, next] : [clip]) {
            const reader = this.#reader(c), source = this.#store.project.sources.find(s => s.id === c.source)
            near.add(c.id)
            if (reader && source) void reader.still(frameTime(c, source, time)).catch(() => undefined)
        }
        this.#trim(near); this.#draw()
    }
    #draw(): void {
        if (this.#wanted) return
        this.#wanted = true
        requestAnimationFrame(() => { this.#wanted = false; if (!this.#store.playing && !this.#gone) this.drawNow(this.#moment) })
    }
    drawNow(time: number): void {
        const p = this.#store.project
        this.#compositor.draw(this.scene.items(p, time, this.canvas.width, this.canvas.height, c => this.#readers.get(c.id)?.reader ?? null), p.background, time)
    }
    toggle(): void { if (this.#store.playing) this.pause(); else void this.play() }
    async play(): Promise<void> {
        const s = this.#store
        if (s.playing || !s.duration) return
        if (s.time >= s.duration - .02) s.seek(0)
        this.#audio ??= new AudioContext({ sampleRate: RATE, latencyHint: "interactive" })
        const run = this.#run
        s.playing = true; s.emit("playing")
        await Promise.race([this.#audio.resume().catch(() => undefined), new Promise(r => setTimeout(r, 300))])
        if (s.playing && run === this.#run) this.#restart()
    }
    dispose(): void {
        this.#stopAll(); this.#gone = true; this.#store.playing = false
        for (const r of this.#readers.values()) r.reader.dispose()
        this.#readers.clear(); this.#compositor.dispose()
        void this.#audio?.close().catch(() => undefined); this.#audio = null
    }
    /** Another file stands behind this source now. */
    renew(id: Id): void {
        const clips = new Set(this.#store.project.tracks.flatMap(t => t.clips).filter(c => c.source === id).map(c => c.id))
        for (const [k, r] of this.#readers) if (clips.has(k)) { r.reader.dispose(); this.#readers.delete(k); this.#compositor.forget(k) }
        if (this.#store.playing) this.#restart(); else this.refresh()
    }
    pause(): void {
        const s = this.#store
        if (!s.playing) return
        this.#stopAll()
        s.playing = false; s.emit("playing"); this.refresh()
    }
    /** While playing: go on from another moment. */
    jump(time: number): void { this.#store.seek(time); if (this.#store.playing) this.#restart() }
    #stopAll(): void {
        this.#run++
        for (const n of this.#sounds) { try { n.stop() } catch { /* not started yet */ } }
        this.#sounds = []
        for (const r of this.#readers.values()) { r.reader.stop(); r.playing = false }
    }
    #prepare(p: Project, time: number): boolean {
        let ready = true
        const near = new Set<Id>()
        for (const track of p.tracks) if (track.kind !== "audio" && !track.hidden) for (const [i, c] of track.clips.entries()) {
            const before = (c.transition?.duration ?? 0) / 2, after = (track.clips[i + 1]?.transition?.duration ?? 0) / 2
            if (c.kind === "text" || time < c.start - before - PREPARE || time >= clipEnd(c) + after) continue
            const source = p.sources.find(s => s.id === c.source), reader = this.#reader(c), r = this.#readers.get(c.id)
            if (!source || !reader || !r) continue
            near.add(c.id)
            const at = frameTime(c, source, Math.max(time, c.start - before))
            if (!r.playing) { r.playing = true; void reader.play(at).catch(() => undefined) }
            if (time >= c.start - before) ready = reader.advance(at) && ready
        }
        for (const [id, r] of this.#readers) if (r.playing && !near.has(id)) { r.reader.stop(); r.playing = false }
        this.#trim(near)
        return ready
    }
    #restart(): void {
        this.#stopAll()
        const run = this.#run, s = this.#store, audio = this.#audio!, from = s.time, began = performance.now()
        this.drawn = this.late = 0
        // The clock of the sound card leads. Without a sound card the clock of the computer does.
        const lead = .12, zero = audio.currentTime + lead
        const sounding = (): boolean => audio.state === "running", silent = !sounding()
        const elapsed = (): number => sounding() ? audio.currentTime - zero : (performance.now() - began) / 1000 - lead
        void this.#feed(run, s.project, from, zero)
        const tick = (): void => {
            if (run !== this.#run) return
            // The sound card woke up late: start again from here, on its clock
            if (silent && sounding()) { s.time = Math.min(s.duration, from + Math.max(0, (performance.now() - began) / 1000 - lead)); this.#restart(); return }
            const time = from + Math.max(0, elapsed())
            if (time >= s.duration) { this.#stopAll(); s.playing = false; s.time = s.duration; s.emit("time"); s.emit("playing"); this.refresh(); return }
            if (!this.#prepare(s.project, time)) this.late++
            this.drawNow(time); this.drawn++
            s.time = time; s.emit("time")
            requestAnimationFrame(tick)
        }
        requestAnimationFrame(tick)
    }
    async #feed(run: number, p: Project, from: number, zero: number): Promise<void> {
        const audio = this.#audio!, end = this.#store.duration
        for (let at = from; at < end && run === this.#run; at += BLOCK) {
            const [left, right] = await mix(p, at, Math.min(end, at + BLOCK))
            if (run !== this.#run) return
            const when = zero + at - from, late = audio.currentTime - when
            if (left.length && late < left.length / RATE) {
                const buffer = audio.createBuffer(2, left.length, RATE), node = audio.createBufferSource()
                buffer.copyToChannel(left, 0); buffer.copyToChannel(right, 1)
                node.buffer = buffer; node.connect(audio.destination); node.start(Math.max(0, when), Math.max(0, late))
                this.#sounds.push(node); node.onended = () => { this.#sounds = this.#sounds.filter(n => n !== node) }
            }
            while (run === this.#run && at + BLOCK - from - (audio.currentTime - zero) > AHEAD) await new Promise(r => setTimeout(r, 50))
        }
    }
}
