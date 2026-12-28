// Mixes the sound of a stretch of the timeline. Playing and exporting both use it, so they sound the same.
import { valueAt } from "./edit"
import { open } from "./media"
import { clipEnd, sourceTime, type Clip, type Project, type Source } from "./types"

export const RATE = 48000

/** Loudness of a clip at a moment, with fades. */
export function gainAt(c: Clip, time: number): number {
    const into = time - c.start, left = clipEnd(c) - time
    let g = valueAt(c, "volume", time)
    if (c.fadeIn > 0 && into < c.fadeIn) g *= Math.sin(Math.max(0, into / c.fadeIn) * Math.PI / 2)
    if (c.fadeOut > 0 && left < c.fadeOut) g *= Math.sin(Math.max(0, left / c.fadeOut) * Math.PI / 2)
    return g
}
export function soundClips(p: Project, from: number, to: number): { clip: Clip; source: Source }[] {
    const sources = new Map(p.sources.map(s => [s.id, s]))
    return p.tracks.filter(t => !t.muted).flatMap(t => t.clips).flatMap(clip => {
        const source = clip.source ? sources.get(clip.source) : undefined
        return source?.hasAudio && !clip.muted && clip.start < to && clipEnd(clip) > from ? [{ clip, source }] : []
    })
}
/** Left and right samples from one second to another. Loud peaks are rounded off instead of cracking. */
export async function mix(p: Project, from: number, to: number): Promise<[Float32Array<ArrayBuffer>, Float32Array<ArrayBuffer>]> {
    const first = Math.round(from * RATE), length = Math.round(to * RATE) - first, out: [Float32Array<ArrayBuffer>, Float32Array<ArrayBuffer>] = [new Float32Array(length), new Float32Array(length)]
    await Promise.all(soundClips(p, from, to).map(({ clip, source }) => add(clip, source, first, length, out).catch(error => console.warn(source.name, error))))
    for (const side of out) for (let i = 0; i < length; i++) { const v = side[i]!, a = Math.abs(v); if (a > .9) side[i] = Math.sign(v) * (.9 + .1 * Math.tanh((a - .9) / .1)) }
    return out
}
async function add(c: Clip, source: Source, first: number, length: number, out: [Float32Array, Float32Array]): Promise<void> {
    const { sound } = await open(source)
    if (!sound) return
    const a = Math.max(0, Math.ceil(c.start * RATE) - first), b = Math.min(length, Math.floor(clipEnd(c) * RATE) - first)
    if (b <= a) return
    const at = (i: number): number => (first + i) / RATE, begin = sourceTime(c, at(a)), end = sourceTime(c, at(b))
    // One continuous piece of the file. It starts a little early: the first sound after a jump is not exact.
    let left: Float32Array | null = null, right: Float32Array | null = null, rate = RATE
    const start = Math.max(0, begin - .1)
    for await (const { buffer, timestamp } of sound.buffers(start, end + .05)) {
        rate = buffer.sampleRate
        if (!left || !right) { const n = Math.ceil((end + .1 - start) * rate) + 2; left = new Float32Array(n); right = new Float32Array(n) }
        const l = buffer.getChannelData(0), r = buffer.numberOfChannels > 1 ? buffer.getChannelData(1) : l, o = Math.round((timestamp - start) * rate)
        const skip = Math.max(0, -o), n = Math.min(l.length, left.length - o)
        if (n > skip) { left.set(l.subarray(skip, n), o + skip); right.set(r.subarray(skip, n), o + skip) }
    }
    if (!left || !right) return
    const step = c.speed * rate / RATE, zero = (begin - start) * rate
    let gain = gainAt(c, at(a)), slope = 0
    for (let i = a; i < b; i++) {
        if ((i - a) % 64 === 0) { gain = gainAt(c, at(i)); slope = (gainAt(c, at(i + 64)) - gain) / 64 }
        const x = zero + (i - a) * step, n = Math.floor(x), f = x - n, g = gain + slope * ((i - a) % 64)
        if (n + 1 >= left.length) break
        out[0][i]! += (left[n]! * (1 - f) + left[n + 1]! * f) * g
        out[1][i]! += (right[n]! * (1 - f) + right[n + 1]! * f) * g
    }
}
