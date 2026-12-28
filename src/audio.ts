// Mixes the sound of a stretch of the timeline. Playing and exporting both use it, so they sound the same.
import { cleanBlock, NoiseProfile, REACH } from "./denoise"
import { valueAt } from "./edit"
import { duckGains, DUCK_AFTER, DUCK_BEFORE, evenGain, Loudness } from "./loudness"
import { open } from "./media"
import { sourceNeeded, stretchBlock } from "./stretch"
import { clipEnd, type Clip, type Id, type Project, type Source } from "./types"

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
type Pair = [Float32Array<ArrayBuffer>, Float32Array<ArrayBuffer>]
const pair = (n: number): Pair => [new Float32Array(n), new Float32Array(n)]
type Part = { clip: Clip; source: Source }

/** Left and right samples from one second to another. Loud peaks are rounded off instead of cracking. */
export async function mix(p: Project, from: number, to: number): Promise<Pair> {
    const first = Math.round(from * RATE), length = Math.round(to * RATE) - first, parts = soundClips(p, from, to), quiet = parts.filter(x => x.clip.duck !== undefined)
    let out: Pair
    if (!quiet.length) out = await layer(parts, first, length)
    else {
        // Everything that is not lowered itself counts as speech, also just before and after this stretch
        const before = Math.round(DUCK_BEFORE * RATE), after = Math.round(DUCK_AFTER * RATE)
        const speech = await layer(soundClips(p, from - DUCK_BEFORE, to + DUCK_AFTER).filter(x => x.clip.duck === undefined), first - before, length + before + after)
        out = [speech[0].slice(before, before + length), speech[1].slice(before, before + length)]
        await Promise.all(quiet.map(async x => {
            const music = await layer([x], first, length), gains = duckGains(speech[0], speech[1], first, length, x.clip.duck!, RATE)
            for (const side of [0, 1] as const) { const a = out[side], b = music[side]; for (let i = 0; i < length; i++) a[i]! += b[i]! * gains[i]! }
        }))
    }
    for (const side of out) for (let i = 0; i < length; i++) { const v = side[i]!, a = Math.abs(v); if (a > .9) side[i] = Math.sign(v) * (.9 + .1 * Math.tanh((a - .9) / .1)) }
    return out
}
async function layer(parts: Part[], first: number, length: number): Promise<Pair> {
    const out = pair(length)
    await Promise.all(parts.map(({ clip, source }) => add(clip, source, first, length, out).catch(error => console.warn(source.name, error))))
    return out
}
/** Samples of the file from one sample number to another; outside the file they are silent. */
async function read(source: Source, from: number, to: number, rate: number): Promise<Pair> {
    const out = pair(Math.max(0, to - from)), { sound } = await open(source)
    if (!sound || to <= 0) return out
    // It starts a little early: the first sound after a jump is not exact
    for await (const { buffer, timestamp } of sound.buffers(Math.max(0, from / rate - .1), Math.max(0, to / rate) + .05)) {
        const l = buffer.getChannelData(0), r = buffer.numberOfChannels > 1 ? buffer.getChannelData(1) : l, o = Math.round(timestamp * rate) - from, times = buffer.sampleRate / rate
        if (times !== 1) {
            // Some AAC files say one rate and hold another
            for (let j = Math.max(0, -o); j < Math.min(Math.floor(l.length / times), out[0].length - o); j++) { const x = j * times, k = Math.floor(x), f = x - k, m = Math.min(l.length - 1, k + 1); out[0][o + j] = l[k]! * (1 - f) + l[m]! * f; out[1][o + j] = r[k]! * (1 - f) + r[m]! * f }
            continue
        }
        const skip = Math.max(0, -o), n = Math.min(l.length, out[0].length - o)
        if (n > skip) { out[0].set(l.subarray(skip, n), o + skip); out[1].set(r.subarray(skip, n), o + skip) }
    }
    return out
}
const profiles = new Map<Id, Promise<Float32Array | null>>()
/** The steady noise of a file, learned once from its first two minutes. */
function profile(source: Source, rate: number): Promise<Float32Array | null> {
    let found = profiles.get(source.id)
    if (!found) {
        found = (async () => {
            const noise = new NoiseProfile(), end = Math.min(source.duration, 120) * rate
            for (let at = 0; at < end; at += rate * 5) { const [l, r] = await read(source, Math.round(at), Math.round(Math.min(end, at + rate * 5)), rate); for (let i = 0; i < l.length; i++) l[i] = (l[i]! + r[i]!) / 2; noise.add(l) }
            return noise.done()
        })()
        profiles.set(source.id, found); found.catch(() => profiles.delete(source.id))
    }
    return found
}
export const forgetSounds = (): void => profiles.clear()
async function add(c: Clip, source: Source, first: number, length: number, out: Pair): Promise<void> {
    const a = Math.max(0, Math.ceil(c.start * RATE) - first), b = Math.min(length, Math.floor(clipEnd(c) * RATE) - first), { audio } = await open(source)
    if (b <= a || !audio) return
    const rate = await audio.getSampleRate(), at = (i: number): number => (first + i) / RATE, keep = c.speed !== 1 && !c.pitch, step = (keep ? 1 : c.speed) * rate / RATE
    const noise = c.clean ? await profile(source, rate) : null
    const load = async (from: number, to: number): Promise<Pair> => {
        if (!noise) return read(source, from, to, rate)
        const raw = await read(source, from - REACH, to + REACH, rate)
        return [cleanBlock(raw[0], from, to - from, noise, c.clean!), cleanBlock(raw[1], from, to - from, noise, c.clean!)]
    }
    // Where the first sample lies, counted in samples of the file from the start of the clip
    const place = (at(a) - c.start) * step * RATE, whole = Math.floor(place), many = Math.ceil((b - a) * step) + 3, zero = place - whole, start = Math.round(c.in * rate)
    let left: Float32Array, right: Float32Array
    if (keep) {
        const need = sourceNeeded(whole, many, c.speed, rate), from = Math.floor(need.from * rate), [l, r] = await load(start + from, start + Math.ceil(need.to * rate))
        ;[left, right] = stretchBlock(l, r, from / rate, whole, many, c.speed, rate)
    } else [left, right] = await load(start + whole, start + whole + many)
    let gain = gainAt(c, at(a)), slope = 0
    for (let i = a; i < b; i++) {
        if ((i - a) % 64 === 0) { gain = gainAt(c, at(i)); slope = (gainAt(c, at(i + 64)) - gain) / 64 }
        const x = zero + (i - a) * step, n = Math.floor(x), f = x - n, g = gain + slope * ((i - a) % 64)
        if (n + 1 >= left.length) break
        out[0][i]! += (left[n]! * (1 - f) + left[n + 1]! * f) * g
        out[1][i]! += (right[n]! * (1 - f) + right[n + 1]! * f) * g
    }
}
/** The volume that makes a clip as loud as speech on the web usually is (-16 LUFS). */
export async function evenVolume(c: Clip, source: Source): Promise<number> {
    const meter = new Loudness(RATE), plain: Clip = { ...c, start: 0, volume: 1, fadeIn: 0, fadeOut: 0 }
    delete plain.keys
    for (let at = 0; at < c.duration; at += 5) { const [l, r] = await layer([{ clip: plain, source }], Math.round(at * RATE), Math.round(Math.min(5, c.duration - at) * RATE)); meter.add(l, r) }
    return Math.min(2, evenGain(meter.value, meter.peak))
}
