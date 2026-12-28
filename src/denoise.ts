export const FFT = 2048
export const HOP = 512

const HALF = FFT >> 1
const QUARTER = FFT >> 2
const BINS = HALF + 1
const LAST_BIN = HALF
const LOG_HALF = 10
const OVERLAP = FFT / HOP
const TEMP_RADIUS = 2
const WIN_FRAMES = TEMP_RADIUS * 2 + 1
const MIN_FRAMES = 8
const CHUNK_FRAMES = 128
const SILENCE_ENERGY = 1e-24

// Percentiles of stationary Gaussian noise magnitudes underestimate the mean:
// interior bins are Rayleigh, DC and Nyquist are half-normal.
const PERCENTILE = 0.15
const RAYLEIGH_CORR = Math.sqrt(Math.PI / (-4 * Math.log(1 - PERCENTILE)))
const HALF_NORMAL_CORR = Math.sqrt(2 / Math.PI) / 0.1891184267

const FLOOR_DB_MAX = -24
const OVER_SUB_MAX = 2

/** Extra source samples needed before and after a block. */
export const REACH: number = (OVERLAP + TEMP_RADIUS) * HOP

const ANALYSIS_WIN = new Float64Array(FFT)
const SYN_WIN = new Float64Array(FFT)
const TW_COS = new Float64Array(HALF)
const TW_SIN = new Float64Array(HALF)
const BIT_REV = new Uint16Array(HALF)

// Synthesis scale folds in both the 1/FFT inverse transform factor and the
// 1/2 overlap-add normalization of periodic sqrt-Hann windows at 75% overlap.
const SYN_SCALE = 0.5 / FFT
for (let n = 0; n < FFT; n++) {
    const w = Math.sin((Math.PI * n) / FFT)
    ANALYSIS_WIN[n] = w
    SYN_WIN[n] = w * SYN_SCALE
}
for (let k = 0; k < HALF; k++) {
    const angle = (2 * Math.PI * k) / FFT
    TW_COS[k] = Math.cos(angle)
    TW_SIN[k] = Math.sin(angle)
}
for (let i = 0; i < HALF; i++) {
    let r = 0
    let x = i
    for (let b = 0; b < LOG_HALF; b++) {
        r = (r << 1) | (x & 1)
        x >>= 1
    }
    BIT_REV[i] = r
}

const fftRe = new Float64Array(HALF)
const fftIm = new Float64Array(HALF)
const rawGain = new Float64Array(BINS)
const timeBuf = new Float64Array(FFT)
const ola = new Float64Array(FFT)

const gainRing: Float64Array[] = []
const specReRing: Float64Array[] = []
const specImRing: Float64Array[] = []
for (let i = 0; i < WIN_FRAMES; i++) {
    gainRing.push(new Float64Array(BINS))
    specReRing.push(new Float64Array(BINS))
    specImRing.push(new Float64Array(BINS))
}

function complexFFT(re: Float64Array, im: Float64Array, sign: number): void {
    for (let len = 2; len <= HALF; len <<= 1) {
        const half = len >> 1
        const step = FFT / len
        for (let i = 0; i < HALF; i += len) {
            let tw = 0
            for (let j = 0; j < half; j++) {
                const wr = TW_COS[tw]!
                const wi = sign * TW_SIN[tw]!
                tw += step
                const a = i + j
                const b = a + half
                const ur = re[a]!
                const ui = im[a]!
                const vr = re[b]!
                const vi = im[b]!
                const tr = wr * vr - wi * vi
                const ti = wr * vi + wi * vr
                re[a] = ur + tr
                im[a] = ui + ti
                re[b] = ur - tr
                im[b] = ui - ti
            }
        }
    }
}

// Expects bit-reversed even/odd windowed samples in fftRe and fftIm.
function forwardRealFFT(outRe: Float64Array, outIm: Float64Array): void {
    complexFFT(fftRe, fftIm, -1)

    const z0r = fftRe[0]!
    const z0i = fftIm[0]!
    outRe[0] = z0r + z0i
    outIm[0] = 0
    outRe[HALF] = z0r - z0i
    outIm[HALF] = 0

    outRe[QUARTER] = fftRe[QUARTER]!
    outIm[QUARTER] = -fftIm[QUARTER]!

    for (let k = 1; k < QUARTER; k++) {
        const mk = HALF - k
        const ar = fftRe[k]!
        const ai = fftIm[k]!
        const br = fftRe[mk]!
        const bi = fftIm[mk]!

        const er = 0.5 * (ar + br)
        const ei = 0.5 * (ai - bi)
        const or = 0.5 * (ai + bi)
        const oi = 0.5 * (br - ar)

        const c = TW_COS[k]!
        const s = TW_SIN[k]!
        const pr = c * or + s * oi
        const pi = c * oi - s * or

        outRe[k] = er + pr
        outIm[k] = ei + pi
        outRe[mk] = er - pr
        outIm[mk] = -ei + pi
    }
}

// Output is scaled by FFT; SYN_WIN cancels both FFT and the OLA factor.
function inverseRealFFT(inRe: Float64Array, inIm: Float64Array, outTime: Float64Array): void {
    const x0 = inRe[0]!
    const xN = inRe[HALF]!
    fftRe[0] = x0 + xN
    fftIm[0] = x0 - xN

    fftRe[QUARTER] = 2 * inRe[QUARTER]!
    fftIm[QUARTER] = -2 * inIm[QUARTER]!

    for (let k = 1; k < QUARTER; k++) {
        const mk = HALF - k
        const xr = inRe[k]!
        const xi = inIm[k]!
        const yr = inRe[mk]!
        const yi = inIm[mk]!

        const er = xr + yr
        const ei = xi - yi
        const dr = xr - yr
        const di = xi + yi

        const c = TW_COS[k]!
        const s = TW_SIN[k]!
        const or = c * dr - s * di
        const oi = c * di + s * dr

        fftRe[k] = er - oi
        fftIm[k] = ei + or
        fftRe[mk] = er + oi
        fftIm[mk] = or - ei
    }

    for (let i = 0; i < HALF; i++) {
        const j = BIT_REV[i]!
        if (j > i) {
            const tr = fftRe[i]!
            fftRe[i] = fftRe[j]!
            fftRe[j] = tr
            const ti = fftIm[i]!
            fftIm[i] = fftIm[j]!
            fftIm[j] = ti
        }
    }

    complexFFT(fftRe, fftIm, 1)

    for (let i = 0; i < HALF; i++) {
        const k = i << 1
        outTime[k] = fftRe[i]!
        outTime[k + 1] = fftIm[i]!
    }
}

function quickSelect(arr: Float32Array, left: number, right: number, k: number): number {
    while (left < right) {
        const mid = (left + right) >> 1
        const pivot = arr[mid]!
        let i = left
        let j = right
        while (i <= j) {
            while (arr[i]! < pivot) i++
            while (arr[j]! > pivot) j--
            if (i <= j) {
                const tmp = arr[i]!
                arr[i] = arr[j]!
                arr[j] = tmp
                i++
                j--
            }
        }
        if (k <= j) {
            right = j
        } else if (k >= i) {
            left = i
        } else {
            return arr[k]!
        }
    }
    return arr[left]!
}

/** Learns the steady noise: call add with mono pieces of the source (any length), then done(). The noise level of every frequency is a low percentile (about 15%) of its magnitude over time, corrected so that it estimates the mean magnitude of steady noise. Ignore frames of digital silence. With fewer than 8 usable frames done() returns null. */
export class NoiseProfile {
    private readonly buf = new Float64Array(FFT)
    private readonly magRe = new Float64Array(BINS)
    private readonly magIm = new Float64Array(BINS)
    private readonly chunks: Float32Array[] = []
    private fill = 0
    private chunkPos = CHUNK_FRAMES
    private frames = 0

    add(mono: Float32Array): void {
        const buf = this.buf
        let pos = 0
        const len = mono.length
        while (pos < len) {
            const need = FFT - this.fill
            const avail = len - pos
            const take = avail < need ? avail : need
            for (let i = 0; i < take; i++) {
                buf[this.fill + i] = mono[pos + i]!
            }
            this.fill += take
            pos += take
            if (this.fill === FFT) {
                this.processFrame()
                buf.copyWithin(0, HOP, FFT)
                this.fill = FFT - HOP
            }
        }
    }

    private processFrame(): void {
        const buf = this.buf
        let sumSq = 0
        for (let i = 0; i < FFT; i++) {
            const s = buf[i]!
            sumSq += s * s
        }
        if (sumSq <= SILENCE_ENERGY) {
            return
        }

        for (let i = 0; i < HALF; i++) {
            const j = BIT_REV[i]!
            const k = i << 1
            fftRe[j] = buf[k]! * ANALYSIS_WIN[k]!
            fftIm[j] = buf[k + 1]! * ANALYSIS_WIN[k + 1]!
        }
        forwardRealFFT(this.magRe, this.magIm)

        if (this.chunkPos === CHUNK_FRAMES) {
            this.chunks.push(new Float32Array(CHUNK_FRAMES * BINS))
            this.chunkPos = 0
        }
        const chunk = this.chunks[this.chunks.length - 1]!
        const offset = this.chunkPos * BINS
        for (let k = 0; k < BINS; k++) {
            const re = this.magRe[k]!
            const im = this.magIm[k]!
            chunk[offset + k] = Math.sqrt(re * re + im * im)
        }
        this.chunkPos++
        this.frames++
    }

    done(): Float32Array<ArrayBuffer> | null {
        const total = this.frames
        if (total < MIN_FRAMES) {
            return null
        }

        const out = new Float32Array(BINS)
        const col = new Float32Array(total)
        const pos = Math.max(0, Math.min(total - 1, (total + 1) * PERCENTILE - 1))
        const lo = Math.floor(pos)
        const frac = pos - lo
        const chunks = this.chunks
        const numChunks = chunks.length

        for (let k = 0; k < BINS; k++) {
            let f = 0
            for (let ci = 0; ci < numChunks; ci++) {
                const chunk = chunks[ci]!
                const rem = total - f
                const count = rem < CHUNK_FRAMES ? rem : CHUNK_FRAMES
                for (let j = 0; j < count; j++) {
                    col[f++] = chunk[j * BINS + k]!
                }
            }

            let pct = quickSelect(col, 0, total - 1, lo)
            if (frac > 0 && lo + 1 < total) {
                let hiVal = col[lo + 1]!
                for (let i = lo + 2; i < total; i++) {
                    const v = col[i]!
                    if (v < hiVal) {
                        hiVal = v
                    }
                }
                pct += (hiVal - pct) * frac
            }

            const corr = k === 0 || k === LAST_BIN ? HALF_NORMAL_CORR : RAYLEIGH_CORR
            out[k] = pct * corr
        }

        return out
    }
}

/** input: source samples from `first - REACH` to `first + length + REACH` (absolute source sample numbers; outside the file: zeros). Returns `length` cleaned samples starting at `first`. strength 0 to 1. */
export function cleanBlock(
    input: Float32Array,
    first: number,
    length: number,
    profile: Float32Array,
    strength: number
): Float32Array<ArrayBuffer> {
    if (length <= 0) {
        return new Float32Array(0)
    }

    const out = new Float32Array(length)
    const s = strength <= 0 ? 0 : strength >= 1 ? 1 : strength
    const inputLen = input.length

    if (s === 0) {
        for (let i = 0; i < length; i++) {
            const idx = REACH + i
            out[i] = idx >= 0 && idx < inputLen ? input[idx]! : 0
        }
        return out
    }

    const overSub = OVER_SUB_MAX * s
    const floor = Math.pow(10, (FLOOR_DB_MAX * s) / 20)
    const blockEnd = first + length
    const inputStart = first - REACH
    const mStart = Math.floor(first / HOP) - (OVERLAP - 1)
    const mEnd = Math.floor((blockEnd - 1) / HOP)
    const aStart = mStart - TEMP_RADIUS
    const aEnd = mEnd + TEMP_RADIUS

    ola.fill(0)
    let aSlot = 0

    for (let a = aStart; a <= aEnd; a++) {
        const inPos = a * HOP - inputStart
        if (inPos >= 0 && inPos + FFT <= inputLen) {
            for (let i = 0; i < HALF; i++) {
                const j = BIT_REV[i]!
                const k = i << 1
                fftRe[j] = input[inPos + k]! * ANALYSIS_WIN[k]!
                fftIm[j] = input[inPos + k + 1]! * ANALYSIS_WIN[k + 1]!
            }
        } else {
            for (let i = 0; i < HALF; i++) {
                const j = BIT_REV[i]!
                const k = i << 1
                const i0 = inPos + k
                const i1 = i0 + 1
                const s0 = i0 >= 0 && i0 < inputLen ? input[i0]! : 0
                const s1 = i1 >= 0 && i1 < inputLen ? input[i1]! : 0
                fftRe[j] = s0 * ANALYSIS_WIN[k]!
                fftIm[j] = s1 * ANALYSIS_WIN[k + 1]!
            }
        }

        const spReA = specReRing[aSlot]!
        const spImA = specImRing[aSlot]!
        forwardRealFFT(spReA, spImA)

        for (let k = 0; k < BINS; k++) {
            const re = spReA[k]!
            const im = spImA[k]!
            const mag2 = re * re + im * im
            const thr = overSub * profile[k]!
            const thr2 = thr * thr
            if (thr2 <= 0) {
                rawGain[k] = 1
            } else if (mag2 <= thr2) {
                rawGain[k] = floor
            } else {
                const g = 1 - thr2 / mag2
                rawGain[k] = g < floor ? floor : g
            }
        }

        const gDst = gainRing[aSlot]!
        gDst[0] = 0.85 * rawGain[0]! + 0.15 * rawGain[1]!
        for (let k = 1; k < LAST_BIN; k++) {
            gDst[k] = 0.15 * rawGain[k - 1]! + 0.7 * rawGain[k]! + 0.15 * rawGain[k + 1]!
        }
        gDst[LAST_BIN] = 0.15 * rawGain[LAST_BIN - 1]! + 0.85 * rawGain[LAST_BIN]!

        if (a >= mStart + TEMP_RADIUS) {
            const s0 = aSlot + 1 >= WIN_FRAMES ? aSlot + 1 - WIN_FRAMES : aSlot + 1
            const s1 = aSlot + 2 >= WIN_FRAMES ? aSlot + 2 - WIN_FRAMES : aSlot + 2
            const s2 = aSlot + 3 >= WIN_FRAMES ? aSlot + 3 - WIN_FRAMES : aSlot + 3
            const s3 = aSlot + 4 >= WIN_FRAMES ? aSlot + 4 - WIN_FRAMES : aSlot + 4
            const g0 = gainRing[s0]!
            const g1 = gainRing[s1]!
            const g2 = gainRing[s2]!
            const g3 = gainRing[s3]!
            const g4 = gDst
            const spRe = specReRing[s2]!
            const spIm = specImRing[s2]!

            for (let k = 0; k < BINS; k++) {
                const g = 0.1 * (g0[k]! + g4[k]!) + 0.2 * (g1[k]! + g3[k]!) + 0.4 * g2[k]!
                spRe[k] = spRe[k]! * g
                spIm[k] = spIm[k]! * g
            }

            inverseRealFFT(spRe, spIm, timeBuf)

            const m = a - TEMP_RADIUS
            const frameStart = m * HOP
            const base = ((frameStart % FFT) + FFT) % FFT
            const firstPart = FFT - base
            for (let w = 0; w < firstPart; w++) {
                ola[base + w] = ola[base + w]! + timeBuf[w]! * SYN_WIN[w]!
            }
            for (let w = firstPart; w < FFT; w++) {
                ola[w - firstPart] = ola[w - firstPart]! + timeBuf[w]! * SYN_WIN[w]!
            }

            const flushStart = frameStart < first ? first : frameStart
            const hopEnd = frameStart + HOP
            const flushEnd = hopEnd < blockEnd ? hopEnd : blockEnd
            for (let idx = flushStart; idx < flushEnd; idx++) {
                out[idx - first] = ola[base + (idx - frameStart)]!
            }
            ola.fill(0, base, base + HOP)
        }

        aSlot = aSlot === WIN_FRAMES - 1 ? 0 : aSlot + 1
    }

    return out
}
